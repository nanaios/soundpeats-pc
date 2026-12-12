//! Frames over a [`Link`]: requests and their answers, for the models that speak SOUNDPEATS'
//! own protocol.

use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::thread;
use std::time::{Duration, Instant};

use crate::link::{Link, LinkKind, Timing};
use crate::proto::{self, Decoder, Frame, cmd, qtil};
use crate::{Result, Trace, err};

/// A frame that is a byte or two short gets them within this time, or never.
const GIVE_UP: Duration = Duration::from_millis(200);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Framing {
    Full,
    /// Without the first four bytes: Bluetooth LE on Qualcomm models.
    Bare,
}

pub struct Device {
    link: Box<dyn Link>,
    rx: Receiver<Vec<u8>>,
    timing: Timing,
    framing: Framing,
    decoder: Decoder,
    /// Frames that arrived while waiting for something else (notifications, late answers).
    pub unsolicited: Vec<Frame>,
    trace: Option<Trace>,
    /// No command before this moment.
    next_write: Instant,
    last_read: Instant,
    closed: bool,
}

impl Device {
    /// `qualcomm`: whether the earbuds have a Qualcomm chip; found out where it matters if it
    /// is not known.
    pub fn new(link: Box<dyn Link>, rx: Receiver<Vec<u8>>, qualcomm: Option<bool>, trace: Option<Trace>) -> Result<Self> {
        let timing = link.timing();
        let now = Instant::now();
        let mut dev = Device {
            framing: if link.kind() == LinkKind::Ble && qualcomm == Some(true) { Framing::Bare } else { Framing::Full },
            link,
            rx,
            timing,
            decoder: Decoder::default(),
            unsolicited: Vec::new(),
            trace,
            next_write: now + timing.ready,
            last_read: now,
            closed: false,
        };
        if dev.kind() == LinkKind::Ble && qualcomm.is_none() {
            dev.detect_framing()?;
        }
        Ok(dev)
    }

    /// Asks with a full frame: whoever takes those answers with one. Qualcomm models complain
    /// about an unknown vendor instead, in a bare frame.
    fn detect_framing(&mut self) -> Result<()> {
        self.send(&Frame::request(cmd::GET_FIRMWARE_VERSION, &[]))?;
        self.framing = Framing::Bare;
        if let Ok(chunk) = self.rx.recv_timeout(self.timing.answer) {
            self.traced("RX", &chunk);
            if matches!(chunk[..], [proto::SOF, _, 0, ..]) {
                self.framing = Framing::Full;
                self.unsolicited = self.decoder.push(&chunk);
            }
        }
        Ok(())
    }

    pub fn kind(&self) -> LinkKind {
        self.link.kind()
    }

    pub fn timing(&self) -> Timing {
        self.timing
    }

    /// The earbuds leave out the first bytes of a frame, as only Qualcomm models do.
    pub fn is_bare(&self) -> bool {
        self.framing == Framing::Bare
    }

    /// True once the link reported that it is gone (serial port closed by the earbuds).
    pub fn is_closed(&self) -> bool {
        self.closed
    }

    fn traced(&mut self, direction: &str, bytes: &[u8]) {
        if let Some(t) = self.trace.as_mut() {
            t(direction, bytes);
        }
    }

    pub fn send(&mut self, frame: &Frame) -> Result<()> {
        if frame.vendor == proto::VENDOR_DEFAULT && proto::is_destructive(frame.command) {
            return err(format!("refusing to send destructive command {}", frame.command));
        }
        let bytes = match self.framing {
            Framing::Full => frame.encode(),
            Framing::Bare => frame.encode_bare(),
        };
        thread::sleep(self.next_write.saturating_duration_since(Instant::now()));
        self.next_write = Instant::now() + self.timing.pace;
        self.traced("TX", &bytes);
        self.link.write(&bytes)
    }

    /// Waits for bytes until `deadline` and returns the frames they complete. `None` when
    /// nothing came.
    fn receive(&mut self, deadline: Instant) -> Option<Vec<Frame>> {
        match self.rx.recv_timeout(deadline.saturating_duration_since(Instant::now())) {
            Ok(chunk) => {
                self.last_read = Instant::now();
                self.traced("RX", &chunk);
                Some(match self.framing {
                    Framing::Full => self.decoder.push(&chunk),
                    Framing::Bare => Frame::decode_bare(&chunk).into_iter().collect(),
                })
            }
            Err(RecvTimeoutError::Timeout) if self.last_read.elapsed() >= GIVE_UP => self.decoder.flush().map(|f| vec![f]),
            Err(RecvTimeoutError::Timeout) => None,
            Err(RecvTimeoutError::Disconnected) => {
                self.closed = true;
                None
            }
        }
    }

    /// Waits until `deadline` for a frame `pick` accepts. Everything else goes to
    /// [`Device::unsolicited`].
    fn wait_for(&mut self, deadline: Instant, mut pick: impl FnMut(&Frame) -> bool) -> Option<Frame> {
        while let Some(frames) = self.receive(deadline) {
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
        None
    }

    /// Sends `command` and waits for its answer. `Ok(None)` means no answer in time: earbuds
    /// stay silent on features they do not have, and on many changes.
    pub fn request(&mut self, command: u16, payload: &[u8], timeout: Duration) -> Result<Option<Frame>> {
        self.send(&Frame::request(command, payload))?;
        Ok(self.wait_for(Instant::now() + timeout, |f| f.answers(command)))
    }

    /// Sends a Qualcomm GAIA v3 command and waits for its response or error frame
    /// (check [`qtil::is_error`] on the result).
    pub fn request_qtil(&mut self, feature: u8, id: u8, payload: &[u8]) -> Result<Option<Frame>> {
        self.send(&qtil::request(feature, id, payload))?;
        Ok(self.wait_for(Instant::now() + self.timing.answer, |f| qtil::answers(f, feature, id)))
    }

    pub fn query(&mut self, command: u16) -> Result<Option<Frame>> {
        self.request(command, &[], self.timing.answer)
    }

    /// Sends several queries in a row and collects the answers as they come, which is much
    /// faster than one after the other when many features are missing. Returns the ids that
    /// stayed without an answer; the answers are in [`Device::unsolicited`].
    pub fn query_all(&mut self, commands: &[u16]) -> Result<Vec<u16>> {
        // Earbuds answer in turn: once the last query is answered, nothing more will come for
        // the ones before it. The version, which all models tell, marks the end.
        const END: u16 = cmd::GET_FIRMWARE_VERSION;
        let mut open: Vec<u16> = Vec::new();
        let mut seen = self.unsolicited.len();
        for &id in commands {
            self.send(&Frame::request(id, &[]))?;
            open.push(id);
            self.wait_for(Instant::now(), |_| false);
            self.close_answered(&mut open, &mut seen);
        }
        if open.is_empty() {
            return Ok(open);
        }
        self.send(&Frame::request(END, &[]))?;
        while !open.is_empty() && self.wait_any(self.timing.quiet) {
            let ended = self.unsolicited[seen..].iter().any(|f| f.answers(END)) && !open.contains(&END);
            self.close_answered(&mut open, &mut seen);
            if ended {
                break;
            }
        }
        Ok(open)
    }

    /// Takes the queries that were answered since the frame number `seen` out of `open`.
    fn close_answered(&self, open: &mut Vec<u16>, seen: &mut usize) {
        let new = &self.unsolicited[*seen..];
        open.retain(|&id| !new.iter().any(|f| f.answers(id)));
        *seen = self.unsolicited.len();
    }

    /// Waits until something arrives, at most `limit`. It ends up in [`Device::unsolicited`];
    /// returns false when nothing came.
    pub fn wait_any(&mut self, limit: Duration) -> bool {
        let Some(frame) = self.wait_for(Instant::now() + limit, |_| true) else { return false };
        self.unsolicited.push(frame);
        true
    }

    /// Collects whatever arrives during `duration`.
    pub fn listen(&mut self, duration: Duration) -> Vec<Frame> {
        self.wait_for(Instant::now() + duration, |_| false);
        std::mem::take(&mut self.unsolicited)
    }
}
