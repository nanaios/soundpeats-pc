//! Request/response handling on top of a [`Link`].

use std::sync::mpsc::{self, Receiver, RecvTimeoutError};
use std::time::{Duration, Instant};

use crate::proto::{self, Frame, SppDecoder, qtil};
use crate::transport::{self, Link, LinkKind};
use crate::{Result, err};

pub const DEFAULT_TIMEOUT: Duration = Duration::from_millis(1500);

pub struct Device {
    link: Box<dyn Link>,
    rx: Receiver<Vec<u8>>,
    decoder: SppDecoder,
    /// Frames that arrived while waiting for something else (notifications, late answers).
    pub unsolicited: Vec<Frame>,
    /// Called with every chunk of raw bytes sent ("TX") or received ("RX").
    pub trace: Option<Box<dyn FnMut(&str, &[u8]) + Send>>,
    closed: bool,
}

impl Device {
    pub fn connect(address: u64, kind: LinkKind) -> Result<Self> {
        let (tx, rx) = mpsc::channel();
        let link = transport::open(address, kind, tx)?;
        Ok(Device { link, rx, decoder: SppDecoder::default(), unsolicited: Vec::new(), trace: None, closed: false })
    }

    pub fn kind(&self) -> LinkKind {
        self.link.kind()
    }

    /// True once the link reported that it is gone (SPP socket closed by the earbuds).
    pub fn is_closed(&self) -> bool {
        self.closed
    }

    pub fn send(&mut self, frame: &Frame) -> Result<()> {
        if proto::is_destructive(frame.command) {
            return err(format!("refusing to send destructive command {}", frame.command));
        }
        let bytes = match self.link.kind() {
            LinkKind::Spp => frame.encode_spp(),
            LinkKind::Ble => frame.encode_ble(),
        };
        if let Some(t) = self.trace.as_mut() {
            t("TX", &bytes);
        }
        self.link.write(&bytes)
    }

    /// Waits for frames until `deadline`; returns the first one `pick` accepts.
    /// Everything else goes to [`Device::unsolicited`].
    fn wait_for(&mut self, deadline: Instant, mut pick: impl FnMut(&Frame) -> bool) -> Option<Frame> {
        loop {
            let now = Instant::now();
            if now >= deadline {
                return None;
            }
            let chunk = match self.rx.recv_timeout(deadline - now) {
                Ok(c) => c,
                Err(RecvTimeoutError::Timeout) => return None,
                Err(RecvTimeoutError::Disconnected) => {
                    self.closed = true;
                    return None;
                }
            };
            if let Some(t) = self.trace.as_mut() {
                t("RX", &chunk);
            }
            let frames = match self.link.kind() {
                LinkKind::Spp => self.decoder.push(&chunk),
                LinkKind::Ble => Frame::decode_ble(&chunk).into_iter().collect(),
            };
            let mut found = None;
            for f in frames {
                if found.is_none() && pick(&f) {
                    found = Some(f);
                } else {
                    self.unsolicited.push(f);
                }
            }
            if found.is_some() {
                return found;
            }
        }
    }

    /// Sends `command` and waits for `command | 0x8000`. `Ok(None)` means no answer in time
    /// (the Air6 Pro stays silent on features it does not have).
    pub fn request(&mut self, command: u16, payload: &[u8], timeout: Duration) -> Result<Option<Frame>> {
        self.send(&Frame::request(command, payload))?;
        Ok(self.wait_for(Instant::now() + timeout, |f| f.is_response_to(command)))
    }

    /// Sends a Qualcomm GAIA v3 command and waits for its response or error frame
    /// (check [`qtil::is_error`] on the result).
    pub fn request_qtil(&mut self, feature: u8, id: u8, payload: &[u8], timeout: Duration) -> Result<Option<Frame>> {
        self.send(&qtil::request(feature, id, payload))?;
        Ok(self.wait_for(Instant::now() + timeout, |f| qtil::answers(f, feature, id)))
    }

    pub fn query(&mut self, command: u16) -> Result<Option<Frame>> {
        self.request(command, &[], DEFAULT_TIMEOUT)
    }

    /// Collects whatever arrives during `duration`.
    pub fn listen(&mut self, duration: Duration) -> Vec<Frame> {
        let deadline = Instant::now() + duration;
        while self.wait_for(deadline, |_| false).is_some() {}
        std::mem::take(&mut self.unsolicited)
    }
}
