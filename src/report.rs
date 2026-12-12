//! A text about one pair of earbuds: what they answer to every query. With it a model can be
//! added without having it. No Bluetooth address, no names of other devices.

use std::fmt::Write;

use crate::driver::{Answer, Driver};
use crate::link::LinkKind;
use crate::model::Family;
use crate::{Result, proto};

pub fn write(driver: &mut dyn Driver) -> Result<String> {
    let answers = driver.answers()?;
    let (model, state) = (driver.model(), driver.state());
    let mut out = String::new();
    let family = match model.family {
        Family::Soundpeats => "SOUNDPEATS",
        Family::Qcy => "QCY",
    };
    let link = match driver.link() {
        LinkKind::Spp => "Bluetooth Classic",
        LinkKind::Ble => "Bluetooth LE",
    };
    let chip = model.chip.map_or("unknown".to_string(), |c| format!("{c:?}"));
    let firmware = state.firmware.as_ref().map_or("unknown", |f| f.raw.as_str());
    let _ = writeln!(out, "{} {}", crate::APP_NAME, env!("CARGO_PKG_VERSION"));
    let _ = writeln!(out, "model     {}", model.name);
    let _ = writeln!(out, "firmware  {firmware}");
    let _ = writeln!(out, "protocol  {family}, chip {chip}, {link}");
    let _ = writeln!(out);
    let silent: Vec<&Answer> = answers.iter().filter(|a| a.payload.is_none()).collect();
    for a in &answers {
        if let Some(p) = &a.payload {
            let _ = writeln!(out, "{:<36} {}", a.query, proto::hex(p));
        }
    }
    if !silent.is_empty() {
        let _ = writeln!(out, "\nno answer:");
        for a in silent {
            let _ = writeln!(out, "{}", a.query);
        }
    }
    Ok(out)
}
