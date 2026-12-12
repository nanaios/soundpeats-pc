//! Control library for SOUNDPEATS earbuds. Unofficial: not made or endorsed by SOUNDPEATS.
//!
//! How the parts fit together: `controller` runs a thread that owns the connection and talks
//! to the GUI. It gets the earbuds from a `driver::Connector` (Windows' Bluetooth in
//! `transport`, or the simulated ones in `sim`) as a `driver::Driver`, one per protocol, which
//! keeps a `state::DeviceState`. `feature` lists what earbuds can do, `model` what is special
//! about each model, `proto` holds the bytes.

/// Name shown to the user, from `display-name` in Cargo.toml (see `build.rs`).
pub const APP_NAME: &str = env!("APP_NAME");

pub mod controller;
pub mod device;
pub mod driver;
pub mod feature;
pub mod link;
pub mod model;
pub mod proto;
pub mod report;
pub mod sim;
pub mod state;

#[cfg(windows)]
pub mod transport;
#[cfg(windows)]
pub mod update;

/// `AABBCCDDEEFF` as `AA:BB:CC:DD:EE:FF`.
pub fn format_address(address: u64) -> String {
    let b = address.to_be_bytes();
    b[2..].iter().map(|x| format!("{x:02X}")).collect::<Vec<_>>().join(":")
}

/// Called with every chunk of bytes sent ("TX") or received ("RX").
pub type Trace = Box<dyn FnMut(&str, &[u8]) + Send>;

/// Prints every chunk with the time since now.
pub fn trace_to_stderr() -> Trace {
    let start = std::time::Instant::now();
    Box::new(move |direction, bytes| eprintln!("[{:7.3}] {direction} {}", start.elapsed().as_secs_f32(), proto::hex(bytes)))
}

#[derive(Debug)]
pub enum Error {
    #[cfg(windows)]
    Windows(windows::core::Error),
    Msg(String),
}

pub type Result<T> = std::result::Result<T, Error>;

impl Error {
    /// Bluetooth is switched off in Windows.
    pub fn is_bluetooth_off(&self) -> bool {
        match self {
            // ERROR_DEVICE_NOT_AVAILABLE
            #[cfg(windows)]
            Error::Windows(e) => e.code().0 as u32 == 0x8007_10DF,
            Error::Msg(_) => false,
        }
    }
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            #[cfg(windows)]
            Error::Windows(e) => write!(f, "{} (0x{:08X})", e.message(), e.code().0 as u32),
            Error::Msg(m) => f.write_str(m),
        }
    }
}

impl std::error::Error for Error {}

#[cfg(windows)]
impl From<windows::core::Error> for Error {
    fn from(e: windows::core::Error) -> Self {
        Error::Windows(e)
    }
}

pub(crate) fn err<T>(msg: impl Into<String>) -> Result<T> {
    Err(Error::Msg(msg.into()))
}
