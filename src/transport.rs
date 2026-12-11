//! Bluetooth links to the earbuds through the WinRT APIs.
//!
//! * SPP: RFCOMM socket on the Serial Port service (what the Android app uses).
//! * BLE: the Qualcomm GAIA GATT service; write to `...1101`, notifications on `...1102`.
//!
//! Received bytes are pushed into an `mpsc::Sender<Vec<u8>>`; framing is up to the caller.

use std::sync::Mutex;
use std::sync::mpsc::Sender;
use std::thread;
use std::time::Duration;

use windows::Devices::Bluetooth::GenericAttributeProfile::{
    GattCharacteristic, GattClientCharacteristicConfigurationDescriptorValue, GattCommunicationStatus,
    GattDeviceService, GattSession, GattValueChangedEventArgs, GattWriteOption,
};
use windows::Devices::Bluetooth::Rfcomm::RfcommServiceId;
use windows::Devices::Bluetooth::{BluetoothCacheMode, BluetoothDevice, BluetoothLEDevice};
use windows::Devices::Enumeration::DeviceInformation;
use windows::Foundation::TypedEventHandler;
use windows::Networking::Sockets::{SocketProtectionLevel, StreamSocket};
use windows::Storage::Streams::{DataReader, DataWriter, InputStreamOptions};
use windows::core::GUID;

use crate::{Result, err};

pub const GAIA_SERVICE: GUID = GUID::from_u128(0x00001100_d102_11e1_9b23_00025b00a5a5);
pub const GAIA_COMMAND: GUID = GUID::from_u128(0x00001101_d102_11e1_9b23_00025b00a5a5);
pub const GAIA_RESPONSE: GUID = GUID::from_u128(0x00001102_d102_11e1_9b23_00025b00a5a5);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LinkKind {
    Spp,
    Ble,
}

pub trait Link: Send {
    fn kind(&self) -> LinkKind;
    fn write(&self, data: &[u8]) -> Result<()>;
}

pub fn open(address: u64, kind: LinkKind, rx: Sender<Vec<u8>>) -> Result<Box<dyn Link>> {
    Ok(match kind {
        LinkKind::Spp => Box::new(SppLink::open(address, rx)?),
        LinkKind::Ble => Box::new(BleLink::open(address, rx)?),
    })
}

/// Part of the name the earbuds announce ("SOUNDPEATS Air6 Pro"), compared case-insensitively.
const DEVICE_NAME: &str = "air6 pro";

/// `(address, name)` of every paired Bluetooth device whose name contains "Air6 Pro".
pub fn paired_devices() -> Result<Vec<(u64, String)>> {
    let selector = BluetoothDevice::GetDeviceSelectorFromPairingState(true)?;
    let infos = DeviceInformation::FindAllAsyncAqsFilter(&selector)?.join()?;
    let mut out = Vec::new();
    for info in infos {
        let name = info.Name()?.to_string();
        if !name.to_lowercase().contains(DEVICE_NAME) {
            continue;
        }
        let dev = BluetoothDevice::FromIdAsync(&info.Id()?)?.join()?;
        out.push((dev.BluetoothAddress()?, name));
    }
    Ok(out)
}

/// Address of the first paired Air6 Pro, if there is one.
pub fn find_paired() -> Result<Option<u64>> {
    Ok(paired_devices()?.first().map(|&(address, _)| address))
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

// ---------------------------------------------------------------------------------------------

pub struct SppLink {
    socket: StreamSocket,
    writer: Mutex<DataWriter>,
}

impl SppLink {
    pub fn open(address: u64, rx: Sender<Vec<u8>>) -> Result<Self> {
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

// ---------------------------------------------------------------------------------------------

pub struct BleLink {
    device: BluetoothLEDevice,
    session: GattSession,
    service: GattDeviceService,
    command: GattCharacteristic,
    response: GattCharacteristic,
    token: i64,
}

/// Right after a previous BLE session was torn down, Windows answers "Unreachable" for a
/// few seconds, so service discovery is retried.
const BLE_ATTEMPTS: u32 = 5;
const BLE_RETRY_DELAY: Duration = Duration::from_millis(1500);

impl BleLink {
    pub fn open(address: u64, rx: Sender<Vec<u8>>) -> Result<Self> {
        let device = BluetoothLEDevice::FromBluetoothAddressAsync(address)?.join()?;
        // Ask Windows to keep the LE link up while we hold the session.
        let session = GattSession::FromDeviceIdAsync(&device.BluetoothDeviceId()?)?.join()?;
        session.SetMaintainConnection(true)?;

        let mut attempt = 1;
        let (service, command, response) = loop {
            match discover(&device) {
                Ok(found) => break found,
                Err(e) if attempt >= BLE_ATTEMPTS => {
                    let _ = session.Close();
                    return err(format!("{e} (gave up after {attempt} attempts)"));
                }
                Err(_) => {
                    attempt += 1;
                    thread::sleep(BLE_RETRY_DELAY);
                }
            }
        };

        let token = response.ValueChanged(&TypedEventHandler::<GattCharacteristic, GattValueChangedEventArgs>::new(
            move |_, args| {
                if let Some(args) = args.as_ref() {
                    let buf = args.CharacteristicValue()?;
                    let mut data = vec![0u8; buf.Length()? as usize];
                    DataReader::FromBuffer(&buf)?.ReadBytes(&mut data)?;
                    let _ = rx.send(data);
                }
                Ok(())
            },
        ))?;
        let st = response
            .WriteClientCharacteristicConfigurationDescriptorAsync(GattClientCharacteristicConfigurationDescriptorValue::Notify)?
            .join()?;
        if st != GattCommunicationStatus::Success {
            let _ = response.RemoveValueChanged(token);
            let _ = session.Close();
            return err(format!("enabling notifications failed ({st:?})"));
        }
        Ok(BleLink { device, session, service, command, response, token })
    }
}

/// GAIA service plus its command and response characteristics.
fn discover(device: &BluetoothLEDevice) -> Result<(GattDeviceService, GattCharacteristic, GattCharacteristic)> {
    let sr = device.GetGattServicesForUuidWithCacheModeAsync(GAIA_SERVICE, BluetoothCacheMode::Uncached)?.join()?;
    let status = sr.Status()?;
    let services = sr.Services()?;
    if status != GattCommunicationStatus::Success || services.Size()? == 0 {
        return err(format!("GAIA GATT service not found ({status:?})"));
    }
    let service = services.GetAt(0)?;
    let found = characteristic(&service, GAIA_COMMAND).and_then(|c| Ok((c, characteristic(&service, GAIA_RESPONSE)?)));
    match found {
        Ok((command, response)) => Ok((service, command, response)),
        Err(e) => {
            let _ = service.Close();
            Err(e)
        }
    }
}

fn characteristic(service: &GattDeviceService, uuid: GUID) -> Result<GattCharacteristic> {
    let r = service.GetCharacteristicsForUuidWithCacheModeAsync(uuid, BluetoothCacheMode::Uncached)?.join()?;
    let c = r.Characteristics()?;
    if r.Status()? != GattCommunicationStatus::Success || c.Size()? == 0 {
        return err(format!("characteristic {uuid:?} not found ({:?})", r.Status()?));
    }
    Ok(c.GetAt(0)?)
}

impl Link for BleLink {
    fn kind(&self) -> LinkKind {
        LinkKind::Ble
    }

    fn write(&self, data: &[u8]) -> Result<()> {
        let w = DataWriter::new()?;
        w.WriteBytes(data)?;
        let r = self.command.WriteValueWithResultAndOptionAsync(&w.DetachBuffer()?, GattWriteOption::WriteWithResponse)?.join()?;
        match r.Status()? {
            GattCommunicationStatus::Success => Ok(()),
            s => err(format!("GATT write failed ({s:?})")),
        }
    }
}

impl Drop for BleLink {
    fn drop(&mut self) {
        let _ = self.response.RemoveValueChanged(self.token);
        let _ = self
            .response
            .WriteClientCharacteristicConfigurationDescriptorAsync(GattClientCharacteristicConfigurationDescriptorValue::None)
            .and_then(|op| op.join());
        let _ = self.service.Close();
        let _ = self.session.SetMaintainConnection(false);
        let _ = self.session.Close();
        let _ = self.device.Close();
    }
}
