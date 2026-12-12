//! What a driver needs from a Bluetooth connection. `transport` has the real ones, `sim` the
//! simulated earbuds. Received bytes arrive on an `mpsc` channel handed over when opening.

use std::time::Duration;

use crate::Result;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LinkKind {
    /// Bluetooth Classic serial port (RFCOMM).
    Spp,
    /// Bluetooth LE GATT service.
    Ble,
}

/// Which link to use.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LinkChoice {
    /// The one that suits the model, and the other one if that fails.
    Auto,
    Only(LinkKind),
}

impl LinkChoice {
    /// The links to try, in order.
    pub fn order(self, prefer_ble: bool) -> Vec<LinkKind> {
        match self {
            LinkChoice::Only(kind) => vec![kind],
            LinkChoice::Auto if prefer_ble => vec![LinkKind::Ble, LinkKind::Spp],
            LinkChoice::Auto => vec![LinkKind::Spp, LinkKind::Ble],
        }
    }
}

/// How fast the earbuds can be talked to.
#[derive(Debug, Clone, Copy)]
pub struct Timing {
    /// Earbuds do not answer right after the link opened: wait this long before the first
    /// command.
    pub ready: Duration,
    /// Between two commands sent in a row.
    pub pace: Duration,
    /// How long to wait for the answer to one command.
    pub answer: Duration,
    /// After a row of queries: what did not answer within this time of silence is not there.
    pub quiet: Duration,
    /// How long to wait for a word about a changed setting before reading it back.
    pub settle: Duration,
    /// The same before reading it back again, when the change does not show yet. Noise control
    /// takes over a second.
    pub settle_more: Duration,
    /// Between looks at something that runs until it stops by itself.
    pub running: Duration,
    /// Between switching noise control off and starting a fit test. Started sooner, the test
    /// reports a bad fit.
    pub before_fit_test: Duration,
}

impl Timing {
    pub const BLUETOOTH: Timing = Timing {
        ready: Duration::from_millis(600),
        pace: Duration::from_millis(50),
        answer: Duration::from_millis(1500),
        quiet: Duration::from_millis(800),
        settle: Duration::from_millis(400),
        settle_more: Duration::from_millis(1200),
        running: Duration::from_secs(5),
        before_fit_test: Duration::from_secs(3),
    };
}

/// A byte pipe: the serial port, or the command and response characteristics of a GATT
/// service. Dropping it closes it.
pub trait Link: Send {
    fn kind(&self) -> LinkKind;
    fn write(&self, data: &[u8]) -> Result<()>;
    fn timing(&self) -> Timing {
        Timing::BLUETOOTH
    }
}

/// The characteristics of one GATT service, named by the 16-bit part of their UUIDs.
/// Notifications arrive as `(characteristic, value)`.
pub trait Gatt: Send {
    fn read(&self, id: u16) -> Result<Vec<u8>>;
    fn write(&self, id: u16, data: &[u8]) -> Result<()>;
    fn timing(&self) -> Timing {
        Timing::BLUETOOTH
    }
}
