//! Control library for SOUNDPEATS earbuds (Air6 Pro, Qualcomm QCC3091). Unofficial: not
//! made or endorsed by SOUNDPEATS.

/// Name shown to the user, from `display-name` in Cargo.toml (see `build.rs`).
pub const APP_NAME: &str = env!("APP_NAME");

pub mod proto;
pub mod state;

#[cfg(windows)]
pub mod controller;
#[cfg(windows)]
pub mod device;
#[cfg(windows)]
pub mod transport;
#[cfg(windows)]
pub mod update;

/// `AABBCCDDEEFF` as `AA:BB:CC:DD:EE:FF`.
pub fn format_address(address: u64) -> String {
    let b = address.to_be_bytes();
    b[2..].iter().map(|x| format!("{x:02X}")).collect::<Vec<_>>().join(":")
}

#[derive(Debug)]
pub enum Error {
    #[cfg(windows)]
    Windows(windows::core::Error),
    Msg(String),
}

pub type Result<T> = std::result::Result<T, Error>;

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
