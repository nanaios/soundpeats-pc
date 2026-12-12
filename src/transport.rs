//! Bluetooth through the WinRT APIs: finding the paired earbuds, and the links to them.
//!
//! * Serial port (RFCOMM) on Bluetooth Classic: works with every model, and is what the
//!   official Android app uses.
//! * Qualcomm's GAIA GATT service on Bluetooth LE: the same frames; write to `...1101`,
//!   notifications on `...1102`.
//! * QCY's GATT service on Bluetooth LE, for the models QCY builds.

use std::sync::Mutex;
use std::sync::mpsc::{self, Sender};
use std::thread;
use std::time::Duration;

use windows::Devices::Bluetooth::Advertisement::{
    BluetoothLEAdvertisementReceivedEventArgs, BluetoothLEAdvertisementWatcher, BluetoothLEScanningMode,
};
use windows::Devices::Bluetooth::GenericAttributeProfile::{
    GattCharacteristic, GattCharacteristicProperties, GattClientCharacteristicConfigurationDescriptorValue,
    GattCommunicationStatus, GattDeviceService, GattSession, GattValueChangedEventArgs, GattWriteOption,
};
use windows::Devices::Bluetooth::Rfcomm::RfcommServiceId;
use windows::Devices::Bluetooth::{BluetoothCacheMode, BluetoothConnectionStatus, BluetoothDevice, BluetoothLEDevice};
use windows::Devices::Enumeration::DeviceInformation;
use windows::Foundation::TypedEventHandler;
use windows::Networking::Sockets::{SocketProtectionLevel, StreamSocket};
use windows::Storage::Streams::{DataReader, DataWriter, IBuffer, InputStreamOptions};
use windows::core::GUID;

use crate::device::Device;
use crate::driver::{Connector, Earbuds, Notifications, OpenGatt};
use crate::link::{Gatt, Link, LinkChoice, LinkKind, Timing};
use crate::model::{self, Model};
use crate::proto::qcy;
use crate::{Result, Trace, err, trace_to_stderr};

const GAIA_SERVICE: GUID = GUID::from_u128(0x00001100_d102_11e1_9b23_00025b00a5a5);
const GAIA_COMMAND: GUID = GUID::from_u128(0x00001101_d102_11e1_9b23_00025b00a5a5);
const GAIA_RESPONSE: GUID = GUID::from_u128(0x00001102_d102_11e1_9b23_00025b00a5a5);

/// A 16-bit id on Bluetooth's base UUID.
const fn base_uuid(id: u16) -> GUID {
    GUID::from_u128(0x00000000_0000_1000_8000_00805f9b34fb | (id as u128) << 96)
}

// --- Finding earbuds --------------------------------------------------------------------------

/// The SOUNDPEATS earbuds paired with this PC, the ones in use first.
pub fn paired_earbuds() -> Result<Vec<Earbuds>> {
    let selector = BluetoothDevice::GetDeviceSelectorFromPairingState(true)?;
    let infos = DeviceInformation::FindAllAsyncAqsFilter(&selector)?.join()?;
    let mut out = Vec::new();
    for info in infos {
        let name = info.Name()?.to_string();
        if model::is_soundpeats(&name) {
            out.push(earbuds(&BluetoothDevice::FromIdAsync(&info.Id()?)?.join()?, name)?);
        }
    }
    out.sort_by_key(|e| !e.connected);
    Ok(out)
}

/// The Bluetooth device with this address, whatever it is.
pub fn earbuds_at(address: u64) -> Result<Earbuds> {
    let device = BluetoothDevice::FromBluetoothAddressAsync(address)?.join()?;
    let name = device.Name()?.to_string();
    earbuds(&device, name)
}

fn earbuds(device: &BluetoothDevice, name: String) -> Result<Earbuds> {
    let connected = device.ConnectionStatus()? == BluetoothConnectionStatus::Connected;
    Ok(Earbuds { address: device.BluetoothAddress()?, name, connected })
}

/// `(service uuid, connection service name)` of every RFCOMM service, for diagnostics.
pub fn rfcomm_services(address: u64) -> Result<Vec<(GUID, String)>> {
    let dev = BluetoothDevice::FromBluetoothAddressAsync(address)?.join()?;
    let res = dev.GetRfcommServicesWithCacheModeAsync(BluetoothCacheMode::Uncached)?.join()?;
    let mut out = Vec::new();
    for s in res.Services()? {
        out.push((s.ServiceId()?.Uuid()?, s.ConnectionServiceName()?.to_string()));
    }
    Ok(out)
}

/// How long to look for the advertisements of earbuds built by QCY.
const SEARCH_TIME: Duration = Duration::from_secs(10);

/// Bluetooth LE address of earbuds built by QCY. It differs from the audio address, which is
/// in their advertisements.
fn find_le_address(audio_address: u64) -> Result<u64> {
    let (tx, rx) = mpsc::channel();
    let watcher = BluetoothLEAdvertisementWatcher::new()?;
    watcher.SetScanningMode(BluetoothLEScanningMode::Active)?;
    let token = watcher.Received(&TypedEventHandler::<BluetoothLEAdvertisementWatcher, BluetoothLEAdvertisementReceivedEventArgs>::new(
        move |_, args| {
            if let Some(args) = args.as_ref() {
                for data in args.Advertisement()?.GetManufacturerDataByCompanyId(qcy::COMPANY)? {
                    if qcy::advertised_addresses(&bytes(&data.Data()?)?).contains(&audio_address) {
                        let _ = tx.send(args.BluetoothAddress()?);
                    }
                }
            }
            Ok(())
        },
    ))?;
    watcher.Start()?;
    let found = rx.recv_timeout(SEARCH_TIME);
    let _ = watcher.Stop();
    let _ = watcher.RemoveReceived(token);
    found.or_else(|_| err("the earbuds do not advertise over Bluetooth LE"))
}

fn bytes(buffer: &IBuffer) -> windows::core::Result<Vec<u8>> {
    let mut data = vec![0u8; buffer.Length()? as usize];
    DataReader::FromBuffer(buffer)?.ReadBytes(&mut data)?;
    Ok(data)
}

// --- Connecting -------------------------------------------------------------------------------

/// The earbuds paired with this PC.
pub struct Bluetooth {
    /// Use these earbuds and no others.
    pub only: Option<Earbuds>,
    /// Print every chunk sent and received.
    pub trace: bool,
}

impl Default for Bluetooth {
    /// `PEATS_TRACE=1` turns on the trace.
    fn default() -> Self {
        Bluetooth { only: None, trace: std::env::var_os("PEATS_TRACE").is_some() }
    }
}

impl Connector for Bluetooth {
    fn earbuds(&self) -> Result<Vec<Earbuds>> {
        match &self.only {
            Some(e) => Ok(vec![e.clone()]),
            None => paired_earbuds(),
        }
    }

    /// Opens the first link of `link` that works.
    fn open_device(&self, earbuds: &Earbuds, link: LinkChoice) -> Result<Device> {
        let model = Model::from_name(&earbuds.name);
        // Without a known chip the device finds out itself.
        let qualcomm = model.chip.map(|_| model.is_qualcomm());
        let mut causes = Vec::new();
        for kind in link.order(model.is_qualcomm()) {
            let (tx, rx) = mpsc::channel();
            let opened = match kind {
                LinkKind::Spp => SppLink::open(earbuds.address, tx).map(|l| Box::new(l) as Box<dyn Link>),
                LinkKind::Ble => GaiaLink::open(earbuds.address, tx).map(|l| Box::new(l) as Box<dyn Link>),
            };
            match opened.and_then(|l| Device::new(l, rx, qualcomm, self.trace())) {
                Ok(device) => return Ok(device),
                Err(e) => causes.push(format!("{kind:?}: {e}")),
            }
        }
        err(causes.join(" / "))
    }

    fn open_qcy(&self, earbuds: &Earbuds) -> Result<OpenGatt> {
        let (gatt, notifications) = QcyGatt::open(find_le_address(earbuds.address)?)?;
        Ok((Box::new(gatt), notifications))
    }

    fn trace(&self) -> Option<Trace> {
        self.trace.then(trace_to_stderr)
    }
}

// --- Serial port --------------------------------------------------------------------------------

struct SppLink {
    socket: StreamSocket,
    writer: Mutex<DataWriter>,
}

impl SppLink {
    fn open(address: u64, rx: Sender<Vec<u8>>) -> Result<Self> {
        let dev = BluetoothDevice::FromBluetoothAddressAsync(address)?.join()?;
        let id = RfcommServiceId::SerialPort()?;
        let res = dev.GetRfcommServicesForIdWithCacheModeAsync(&id, BluetoothCacheMode::Uncached)?.join()?;
        let services = res.Services()?;
        if services.Size()? == 0 {
            return err(format!("SPP service not found (BluetoothError {:?})", res.Error()?));
        }
        let svc = services.GetAt(0)?;
        let socket = StreamSocket::new()?;
        socket
            .ConnectWithProtectionLevelAsync(
                &svc.ConnectionHostName()?,
                &svc.ConnectionServiceName()?,
                SocketProtectionLevel::BluetoothEncryptionAllowNullAuthentication,
            )?
            .join()?;

        let writer = DataWriter::CreateDataWriter(&socket.OutputStream()?)?;
        let reader = DataReader::CreateDataReader(&socket.InputStream()?)?;
        reader.SetInputStreamOptions(InputStreamOptions::Partial)?;
        thread::Builder::new()
            .name("spp-reader".into())
            .spawn(move || {
                loop {
                    let n = match reader.LoadAsync(1024).and_then(|op| op.join()) {
                        Ok(0) | Err(_) => break, // closed by either side
                        Ok(n) => n,
                    };
                    let mut buf = vec![0u8; n as usize];
                    if reader.ReadBytes(&mut buf).is_err() || rx.send(buf).is_err() {
                        break;
                    }
                }
            })
            .map_err(|e| crate::Error::Msg(e.to_string()))?;

        Ok(SppLink { socket, writer: Mutex::new(writer) })
    }
}

impl Link for SppLink {
    fn kind(&self) -> LinkKind {
        LinkKind::Spp
    }

    fn write(&self, data: &[u8]) -> Result<()> {
        let w = self.writer.lock().unwrap();
        w.WriteBytes(data)?;
        w.StoreAsync()?.join()?;
        w.FlushAsync()?.join()?;
        Ok(())
    }
}

impl Drop for SppLink {
    fn drop(&mut self) {
        let _ = self.socket.Close();
    }
}

// --- GATT ---------------------------------------------------------------------------------------

/// One GATT service, kept connected.
struct Service {
    device: BluetoothLEDevice,
    session: GattSession,
    service: GattDeviceService,
    characteristics: Vec<(GUID, GattCharacteristic)>,
    /// Characteristics that send notifications, with their event tokens.
    subscribed: Vec<(GattCharacteristic, i64)>,
}

/// Right after a previous BLE session was torn down, Windows answers "Unreachable" for a
/// few seconds, so service discovery is retried.
const BLE_ATTEMPTS: u32 = 5;
const BLE_RETRY_DELAY: Duration = Duration::from_millis(1500);

impl Service {
    /// `wanted`: characteristics to look for, and whether the service must have them.
    fn open(address: u64, service: GUID, wanted: &[(GUID, bool)]) -> Result<Self> {
        let device = BluetoothLEDevice::FromBluetoothAddressAsync(address)?.join()?;
        // Ask Windows to keep the LE link up while we hold the session.
        let session = GattSession::FromDeviceIdAsync(&device.BluetoothDeviceId()?)?.join()?;
        session.SetMaintainConnection(true)?;

        let mut attempt = 1;
        loop {
            match discover(&device, service, wanted) {
                Ok((service, characteristics)) => {
                    return Ok(Service { device, session, service, characteristics, subscribed: Vec::new() });
                }
                Err(e) if attempt >= BLE_ATTEMPTS => {
                    let _ = session.Close();
                    return err(format!("{e} (gave up after {attempt} attempts)"));
                }
                Err(_) => {
                    attempt += 1;
                    thread::sleep(BLE_RETRY_DELAY);
                }
            }
        }
    }

    fn get(&self, uuid: GUID) -> Result<&GattCharacteristic> {
        match self.characteristics.iter().find(|c| c.0 == uuid) {
            Some((_, c)) => Ok(c),
            None => err(format!("characteristic {uuid:?} not found")),
        }
    }

    fn has(&self, uuid: GUID, property: GattCharacteristicProperties) -> bool {
        self.get(uuid).is_ok_and(|c| c.CharacteristicProperties().is_ok_and(|p| p.contains(property)))
    }

    /// Calls `on_value` with every notification of a characteristic.
    fn subscribe(&mut self, uuid: GUID, on_value: impl Fn(Vec<u8>) + Send + 'static) -> Result<()> {
        let c = self.get(uuid)?.clone();
        let token = c.ValueChanged(&TypedEventHandler::<GattCharacteristic, GattValueChangedEventArgs>::new(move |_, args| {
            if let Some(args) = args.as_ref() {
                on_value(bytes(&args.CharacteristicValue()?)?);
            }
            Ok(())
        }))?;
        self.subscribed.push((c.clone(), token));
        let status = c
            .WriteClientCharacteristicConfigurationDescriptorAsync(GattClientCharacteristicConfigurationDescriptorValue::Notify)?
            .join()?;
        if status != GattCommunicationStatus::Success {
            return err(format!("enabling notifications failed ({status:?})"));
        }
        Ok(())
    }

    fn read(&self, uuid: GUID) -> Result<Vec<u8>> {
        let r = self.get(uuid)?.ReadValueWithCacheModeAsync(BluetoothCacheMode::Uncached)?.join()?;
        match r.Status()? {
            GattCommunicationStatus::Success => Ok(bytes(&r.Value()?)?),
            s => err(format!("GATT read failed ({s:?})")),
        }
    }

    fn write(&self, uuid: GUID, data: &[u8]) -> Result<()> {
        let w = DataWriter::new()?;
        w.WriteBytes(data)?;
        // Some characteristics only take writes that are not acknowledged.
        let option = if self.has(uuid, GattCharacteristicProperties::Write) {
            GattWriteOption::WriteWithResponse
        } else {
            GattWriteOption::WriteWithoutResponse
        };
        let r = self.get(uuid)?.WriteValueWithResultAndOptionAsync(&w.DetachBuffer()?, option)?.join()?;
        match r.Status()? {
            GattCommunicationStatus::Success => Ok(()),
            s => err(format!("GATT write failed ({s:?})")),
        }
    }
}

impl Drop for Service {
    fn drop(&mut self) {
        for (c, token) in &self.subscribed {
            let _ = c.RemoveValueChanged(*token);
            let _ = c
                .WriteClientCharacteristicConfigurationDescriptorAsync(GattClientCharacteristicConfigurationDescriptorValue::None)
                .and_then(|op| op.join());
        }
        let _ = self.service.Close();
        let _ = self.session.SetMaintainConnection(false);
        let _ = self.session.Close();
        let _ = self.device.Close();
    }
}

type Found = (GattDeviceService, Vec<(GUID, GattCharacteristic)>);

fn discover(device: &BluetoothLEDevice, service: GUID, wanted: &[(GUID, bool)]) -> Result<Found> {
    let sr = device.GetGattServicesForUuidWithCacheModeAsync(service, BluetoothCacheMode::Uncached)?.join()?;
    let status = sr.Status()?;
    let services = sr.Services()?;
    if status != GattCommunicationStatus::Success || services.Size()? == 0 {
        return err(format!("GATT service not found ({status:?})"));
    }
    let service = services.GetAt(0)?;
    let mut found = Vec::new();
    for &(uuid, required) in wanted {
        match characteristic(&service, uuid) {
            Ok(c) => found.push((uuid, c)),
            Err(e) if required => {
                let _ = service.Close();
                return Err(e);
            }
            Err(_) => {}
        }
    }
    Ok((service, found))
}

fn characteristic(service: &GattDeviceService, uuid: GUID) -> Result<GattCharacteristic> {
    let r = service.GetCharacteristicsForUuidWithCacheModeAsync(uuid, BluetoothCacheMode::Uncached)?.join()?;
    let c = r.Characteristics()?;
    if r.Status()? != GattCommunicationStatus::Success || c.Size()? == 0 {
        return err(format!("characteristic {uuid:?} not found ({:?})", r.Status()?));
    }
    Ok(c.GetAt(0)?)
}

/// SOUNDPEATS' frames over Qualcomm's GAIA service. The models on other chips have this
/// service too.
struct GaiaLink(Service);

impl GaiaLink {
    fn open(address: u64, rx: Sender<Vec<u8>>) -> Result<Self> {
        let mut service = Service::open(address, GAIA_SERVICE, &[(GAIA_COMMAND, true), (GAIA_RESPONSE, true)])?;
        service.subscribe(GAIA_RESPONSE, move |value| {
            let _ = rx.send(value);
        })?;
        Ok(GaiaLink(service))
    }
}

impl Link for GaiaLink {
    fn kind(&self) -> LinkKind {
        LinkKind::Ble
    }

    /// Unlike the serial port, this answers right away.
    fn timing(&self) -> Timing {
        Timing { ready: Duration::ZERO, ..Timing::BLUETOOTH }
    }

    fn write(&self, data: &[u8]) -> Result<()> {
        self.0.write(GAIA_COMMAND, data)
    }
}

struct QcyGatt(Service);

impl QcyGatt {
    fn open(address: u64) -> Result<(Self, Notifications)> {
        const WANTED: &[(u16, bool)] = &[
            (qcy::COMMAND, true),
            (qcy::SETTINGS, true),
            (qcy::VERSION, true),
            (qcy::BATTERY, true),
            (qcy::GESTURES, true),
            (qcy::PROMPT_LANGUAGE, false),
            (qcy::EQ, false),
        ];
        let wanted: Vec<(GUID, bool)> = WANTED.iter().map(|&(id, required)| (base_uuid(id), required)).collect();
        let mut service = Service::open(address, base_uuid(qcy::SERVICE), &wanted)?;
        let (tx, rx) = mpsc::channel();
        for id in [qcy::SETTINGS, qcy::BATTERY] {
            if service.has(base_uuid(id), GattCharacteristicProperties::Notify) {
                let tx = tx.clone();
                service.subscribe(base_uuid(id), move |value| {
                    let _ = tx.send((id, value));
                })?;
            }
        }
        Ok((QcyGatt(service), rx))
    }
}

impl Gatt for QcyGatt {
    fn read(&self, id: u16) -> Result<Vec<u8>> {
        self.0.read(base_uuid(id))
    }

    fn write(&self, id: u16, data: &[u8]) -> Result<()> {
        self.0.write(base_uuid(id), data)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn uuids_on_the_base() {
        assert_eq!(base_uuid(0xA001), GUID::from_u128(0x0000a001_0000_1000_8000_00805f9b34fb));
        assert_eq!(base_uuid(0x0008), GUID::from_u128(0x00000008_0000_1000_8000_00805f9b34fb));
    }
}
