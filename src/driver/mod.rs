//! One driver per protocol. A driver owns the link to the connected earbuds and keeps their
//! state: it asks for everything a SOUNDPEATS model could have, and what gets an answer is
//! what this model has. So a new model needs no code; its exceptions go into `model`.

mod qcy;
mod soundpeats;

use std::sync::mpsc::Receiver;
use std::time::Duration;

use crate::device::Device;
use crate::feature::Setting;
use crate::link::{Gatt, LinkChoice, LinkKind};
use crate::model::{Family, Model};
use crate::state::DeviceState;
use crate::{Result, Trace};

/// Something that did not work although the earbuds are there.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Problem {
    /// The EQ refused the change.
    Eq,
    /// The fit test did not start.
    FitTest,
    /// The fit test ended without a result.
    NoFitResult,
}

/// One answer of the earbuds, for the report about a model.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Answer {
    /// What was asked, e.g. `0310 GET_NOISE_CANCELLATION_MODE`.
    pub query: String,
    /// `None`: the earbuds did not answer.
    pub payload: Option<Vec<u8>>,
}

/// Errors mean that the link is gone.
pub trait Driver: Send {
    fn link(&self) -> LinkKind;
    fn model(&self) -> &Model;
    fn state(&self) -> &DeviceState;

    /// Reads everything. Calls `progress` once most of it is there.
    fn read_all(&mut self, progress: &mut dyn FnMut(&Model, &DeviceState)) -> Result<()>;
    fn read_battery(&mut self) -> Result<()>;

    /// Sends a setting, once, and reads it back: afterwards the state says what the earbuds
    /// made of it. Settings that restart the earbuds (see [`Model::restarts_after`]) are only
    /// sent.
    fn set(&mut self, setting: &Setting) -> Result<Option<Problem>>;

    /// Starts or stops the fit test. It ends by itself when the result is there; see
    /// [`Driver::listen`].
    fn fit_test(&mut self, start: bool) -> Result<Option<Problem>>;

    /// Takes in what the earbuds send on their own during `wait`.
    fn listen(&mut self, wait: Duration) -> Result<Option<Problem>>;

    /// Asks for everything again, also for what the app does not use.
    fn answers(&mut self) -> Result<Vec<Answer>>;
}

/// Earbuds that can be connected to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Earbuds {
    pub address: u64,
    /// Bluetooth name.
    pub name: String,
    /// In use as this PC's headset.
    pub connected: bool,
}

/// What a GATT service sends on its own, as `(characteristic, value)`.
pub type Notifications = Receiver<(u16, Vec<u8>)>;
pub type OpenGatt = (Box<dyn Gatt>, Notifications);

/// Where earbuds come from: Windows (`transport`) or the simulator (`sim`).
pub trait Connector: Send {
    /// The SOUNDPEATS earbuds paired with this PC, the ones in use first.
    fn earbuds(&self) -> Result<Vec<Earbuds>>;

    /// Opens earbuds that speak SOUNDPEATS' own protocol.
    fn open_device(&self, earbuds: &Earbuds, link: LinkChoice) -> Result<Device>;

    /// Opens the GATT service of earbuds built by QCY.
    fn open_qcy(&self, earbuds: &Earbuds) -> Result<OpenGatt>;

    /// What to do with the bytes of a new connection, if anything.
    fn trace(&self) -> Option<Trace>;

    /// Opens earbuds with the driver for their protocol. A driver for another protocol goes
    /// here.
    fn open(&self, earbuds: &Earbuds, link: LinkChoice) -> Result<Box<dyn Driver>> {
        let model = Model::from_name(&earbuds.name);
        Ok(match model.family {
            Family::Soundpeats => Box::new(soundpeats::Soundpeats::new(self.open_device(earbuds, link)?, model)),
            Family::Qcy => {
                let (gatt, notifications) = self.open_qcy(earbuds)?;
                Box::new(qcy::Qcy::new(gatt, notifications, model, self.trace()))
            }
        })
    }

    /// Earbuds that restart: time until the first attempt to connect, then between attempts.
    fn restart_waits(&self) -> (Duration, Duration) {
        (Duration::from_secs(6), Duration::from_secs(4))
    }
}
