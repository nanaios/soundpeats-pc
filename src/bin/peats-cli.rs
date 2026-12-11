//! Command-line tool for the SOUNDPEATS Air6 Pro (testing and protocol exploration).
//!
//! peats-cli [--ble] [--addr AA:BB:CC:DD:EE:FF] [-v] <verb> [args]
//!   (without --addr, the first paired Air6 Pro is used)
//!   status          read battery, firmware and the main settings (default)
//!   scan            send every known read-only query and print the raw answers
//!   get <id>        send one query (decimal or 0x hex id)
//!   anc <off|anc|transparency|0|1|2>   set noise control, then read it back
//!   set <id> <hex> [<readback id>]     send a setter (payload in hex), optionally read a value before/after
//!   listen <sec>    print frames the earbuds send on their own
//!   reboot <multipoint|ldac> <on|off>  change a setting that reboots the earbuds, through the
//!                   same Controller the GUI uses, and time the reconnection
//!   raw <vendor> <cmd> [<hex>|-] [<ms>]  send any frame (e.g. vendor 0x001D = Qualcomm GAIA v3)
//!                   and print what arrives within <ms> (default 1500)
//!   eq              read the Qualcomm EQ (presets, selection, user bands)
//!   pulse <set> <get> [<sec>]  send <set> 01, watch <get> for <sec> s (default 5), send <set> 00
//!   selftest        reversible changes through the Controller (Dolby, prompt volume, EQ), restored after
//!   fit             run a fit test through the Controller (plays a test tone: wear the earbuds)
//!   services        list the RFCOMM services of the device
//!   devices         list the paired Air6 Pro earbuds
//!   update-check    show the newest release on GitHub (`SOUNDPEATS_UPDATE_URL` replaces the API address)
//!   update-download download the newest release's installer and check its SHA-256 (does not run it)

use std::process::ExitCode;
use std::time::{Duration, Instant};

use peats::controller::{Command, Connection, Controller, Event};
use peats::device::Device;
use peats::proto::{self, Frame, NoiseControl, cmd, command_name, hex, qtil};
use peats::transport::{self, LinkKind};

fn main() -> ExitCode {
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    let ble = take_flag(&mut args, "--ble");
    let verbose = take_flag(&mut args, "-v");
    let mut address = None;
    if let Some(i) = args.iter().position(|a| a == "--addr") {
        if i + 1 >= args.len() {
            return usage("--addr needs a value");
        }
        match u64::from_str_radix(&args[i + 1].replace(':', ""), 16) {
            Ok(a) => address = Some(a),
            Err(_) => return usage("bad --addr"),
        }
        args.drain(i..=i + 1);
    }
    let verb = args.first().cloned().unwrap_or_else(|| "status".into());

    if verb == "update-check" || verb == "update-download" {
        return update(verb == "update-download");
    }
    if verb == "devices" {
        return match transport::paired_devices() {
            Ok(list) if list.is_empty() => {
                println!("no paired Air6 Pro");
                ExitCode::FAILURE
            }
            Ok(list) => {
                for (a, name) in list {
                    println!("{}  {name}", peats::format_address(a));
                }
                ExitCode::SUCCESS
            }
            Err(e) => fail(e),
        };
    }
    let address = match address {
        Some(a) => a,
        None => match transport::find_paired() {
            Ok(Some(a)) => a,
            Ok(None) => return usage("no paired Air6 Pro found (pair it in the Windows settings, or pass --addr)"),
            Err(e) => return fail(e),
        },
    };
    if verbose {
        eprintln!("device {}", peats::format_address(address));
    }

    if verb == "services" {
        return match transport::rfcomm_services(address) {
            Ok(list) => {
                for (uuid, name) in list {
                    println!("{uuid:?}  {name}");
                }
                ExitCode::SUCCESS
            }
            Err(e) => fail(e),
        };
    }

    let kind = if ble { LinkKind::Ble } else { LinkKind::Spp };
    if verb == "reboot" {
        // Same code path as the GUI: drive the Controller thread.
        let on = match args.get(2).map(String::as_str) {
            Some("on") => true,
            Some("off") => false,
            _ => return usage("reboot <multipoint|ldac> <on|off>"),
        };
        let command = match args.get(1).map(String::as_str) {
            Some("multipoint") => Command::SetMultipoint(on),
            Some("ldac") => Command::SetLdac(on),
            _ => return usage("reboot <multipoint|ldac> <on|off>"),
        };
        return reboot_test(address, kind, command);
    }
    if verb == "fit" {
        return fit_test(address, kind);
    }
    if verb == "selftest" {
        return self_test(address, kind);
    }
    let mut dev = match Device::connect(address, kind) {
        Ok(d) => d,
        Err(e) => return fail(e),
    };
    if verbose {
        dev.trace = Some(Box::new(|dir, b| println!("    {dir} {}", hex(b))));
    }
    println!("connected via {kind:?}");

    let result = match verb.as_str() {
        "status" => status(&mut dev),
        "scan" => scan(&mut dev),
        "eq" => eq_status(&mut dev),
        "eqlag" => eq_lag(&mut dev),
        "pulse" => match (args.get(1).and_then(|s| parse_id(s)), args.get(2).and_then(|s| parse_id(s))) {
            (Some(set), Some(get)) => pulse(&mut dev, set, get, args.get(3).and_then(|s| s.parse().ok()).unwrap_or(5)),
            _ => return usage("pulse <set id> <get id> [<seconds>]"),
        },
        "get" => match args.get(1).and_then(|s| parse_id(s)) {
            Some(id) => get(&mut dev, id),
            None => return usage("get <id>"),
        },
        "set" => match (args.get(1).and_then(|s| parse_id(s)), args.get(2).and_then(|s| parse_hex(s)), args.get(3)) {
            (Some(id), Some(payload), readback) => set(&mut dev, id, &payload, readback.and_then(|s| parse_id(s))),
            _ => return usage("set <id> <hex payload> [<readback id>]"),
        },
        "anc" => match args.get(1).and_then(|s| parse_noise(s)) {
            Some(mode) => anc(&mut dev, mode),
            None => return usage("anc <off|anc|transparency>"),
        },
        "raw" => match (args.get(1).and_then(|s| parse_id(s)), args.get(2).and_then(|s| parse_id(s))) {
            (Some(vendor), Some(command)) => {
                let payload = match args.get(3).map(String::as_str) {
                    None | Some("-") => Vec::new(),
                    Some(s) => match parse_hex(s) {
                        Some(p) => p,
                        None => return usage("raw: bad payload"),
                    },
                };
                let wait = args.get(4).and_then(|s| s.parse().ok()).unwrap_or(1500);
                raw(&mut dev, vendor, command, &payload, Duration::from_millis(wait))
            }
            _ => return usage("raw <vendor> <command> [<hex payload>|-] [<wait ms>]"),
        },
        "listen" => {
            let secs = args.get(1).and_then(|s| s.parse().ok()).unwrap_or(10);
            println!("listening for {secs} s ...");
            for f in dev.listen(Duration::from_secs(secs)) {
                print_frame("FRAME", &f);
            }
            Ok(())
        }
        other => return usage(&format!("unknown verb {other}")),
    };
    for f in std::mem::take(&mut dev.unsolicited) {
        print_frame("OTHER", &f);
    }
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => fail(e),
    }
}

/// Connects through the Controller, sends a setting that reboots the earbuds and logs every
/// event with its time until the Controller has reconnected and read the state again.
fn reboot_test(address: u64, kind: LinkKind, command: Command) -> ExitCode {
    let ctl = Controller::spawn(Some(address), || {});
    let start = Instant::now();
    let log = |e: &Event| {
        let t = start.elapsed().as_secs_f32();
        match e {
            Event::State(s) => println!(
                "[{t:6.1}s] State multipoint={:?} ldac={:?} game={:?} noise={:?} battery L={:?} R={:?}",
                s.multipoint, s.ldac, s.game_mode, s.noise_control, s.battery_left, s.battery_right
            ),
            other => println!("[{t:6.1}s] {other:?}"),
        }
    };
    // Wait for `pred` to match an event; false on timeout or connection failure.
    let wait = |pred: &dyn Fn(&Event) -> bool, timeout: Duration| -> bool {
        let deadline = Instant::now() + timeout;
        while let Some(left) = deadline.checked_duration_since(Instant::now()) {
            match ctl.events.recv_timeout(left) {
                Ok(e) => {
                    log(&e);
                    if pred(&e) {
                        return true;
                    }
                    if matches!(e, Event::Connection(Connection::Disconnected)) {
                        return false;
                    }
                }
                Err(_) => return false,
            }
        }
        false
    };
    // The key mapping is the last of STATE_QUERIES, so once it is filled the full read is done.
    let is_state = |e: &Event| matches!(e, Event::State(s) if !s.key_mapping.is_empty());

    ctl.send(Command::Connect(kind));
    if !wait(&is_state, Duration::from_secs(60)) {
        eprintln!("initial connection failed");
        return ExitCode::FAILURE;
    }
    println!("[{:6.1}s] >>> sending {command:?}", start.elapsed().as_secs_f32());
    ctl.send(command);
    // The controller first reports the link as going away, then reconnects.
    if !wait(&|e| matches!(e, Event::Connection(Connection::Connecting(_))), Duration::from_secs(10)) {
        eprintln!("the controller did not start waiting for the reboot");
        return ExitCode::FAILURE;
    }
    let sent = Instant::now();
    if !wait(&is_state, Duration::from_secs(90)) {
        eprintln!("did not come back within 90 s");
        return ExitCode::FAILURE;
    }
    println!(">>> back after {:.1} s", sent.elapsed().as_secs_f32());
    ExitCode::SUCCESS
}

fn status(dev: &mut Device) -> peats::Result<()> {
    let q = |dev: &mut Device, id| dev.query(id);
    if let Some(f) = q(dev, cmd::GET_FIRMWARE_VERSION)?
        && let Some(fw) = proto::firmware(&f)
    {
        println!("firmware      {} ({}), raw \"{}\"", fw.version, fw.code, fw.raw);
    }
    let pct = |f: Option<Frame>| f.as_ref().and_then(proto::battery_percent).map_or("?".into(), |p| format!("{p}%"));
    let l = pct(q(dev, cmd::GET_LEFT_BATTERY)?);
    let r = pct(q(dev, cmd::GET_RIGHT_BATTERY)?);
    let c = pct(q(dev, cmd::GET_CASE_BATTERY)?);
    println!("battery       L {l}  R {r}  case {c}");
    let nc = q(dev, cmd::GET_NOISE_CANCELLATION_MODE)?.as_ref().and_then(proto::noise_control);
    println!("noise control {nc:?}");
    let scene = |f: Option<Frame>| f.as_ref().and_then(proto::active_scene).map_or("?".into(), |s| format!("0x{s:02X}"));
    println!("ANC scene     {}", scene(q(dev, cmd::GET_NOISE_CANCELLATION_SCENE)?));
    println!("transp. scene {}", scene(q(dev, cmd::GET_TRANSPARENCY_SCENE_MODE)?));
    for (label, id) in [
        ("game mode", cmd::GET_GAME_MODE_STATUS),
        ("wear detect", cmd::GET_IN_EAR_DETECTION_STATUS),
        ("touch off", cmd::GET_TOUCH_DISABLE_STATUS),
        ("multipoint", cmd::GET_1TO2_STATUS),
        ("LDAC", cmd::GET_LDAC_STATUS),
        ("LE audio", cmd::GET_LE_AUDIO_STATUS),
    ] {
        let v = q(dev, id)?.as_ref().and_then(proto::switch_state);
        println!("{label:<13} {}", v.map_or("?", |b| if b { "on" } else { "off" }));
    }
    for (label, id) in [
        ("Dolby", cmd::GET_DOLBY_EFFECT_STATUS),
        ("drainage", cmd::GET_WATER_DRAINAGE_STATUS),
        ("ring left", cmd::GET_LEFT_EAR_RING_STATUS),
        ("ring right", cmd::GET_RIGHT_EAR_RING_STATUS),
    ] {
        let v = q(dev, id)?.as_ref().and_then(proto::switch_state);
        println!("{label:<13} {}", v.map_or("?", |b| if b { "on" } else { "off" }));
    }
    let vol = q(dev, cmd::GET_PROMPT_VOLUME)?.as_ref().and_then(proto::percent);
    let lang = q(dev, cmd::GET_VOICE_LANGUAGE)?.as_ref().and_then(proto::voice_language);
    let lang = proto::VOICE_LANGUAGES.iter().find(|l| Some(l.0) == lang).map_or("?", |l| l.1);
    println!("prompt tones  volume {}  language {lang}", vol.map_or("?".into(), |v| format!("{v}%")));
    if let Some(f) = q(dev, cmd::GET_CUSTOM_OPERATION_MAPPING)? {
        println!("touch controls");
        for (g, a) in proto::key_mapping(&f).unwrap_or_default() {
            println!("  {:<14} -> {}", proto::gesture_name(g), proto::action_name(a));
        }
    }
    eq_status(dev)
}

/// The Qualcomm EQ (GAIA v3 music processing), read-only.
fn eq_status(dev: &mut Device) -> peats::Result<()> {
    let mp = qtil::FEATURE_MUSIC_PROCESSING;
    let ask = |dev: &mut Device, id, payload: &[u8]| -> peats::Result<Option<Frame>> {
        Ok(dev.request_qtil(mp, id, payload, Duration::from_millis(1500))?.filter(|f| !qtil::is_error(f)))
    };
    let Some(presets) = ask(dev, qtil::EQ_GET_PRESETS, &[])? else {
        println!("EQ            (no Qualcomm EQ)");
        return Ok(());
    };
    let selected = ask(dev, qtil::EQ_GET_SELECTED, &[])?.and_then(|f| f.payload.first().copied());
    let name = |p: u8| match p {
        qtil::PRESET_OFF => "off".to_string(),
        qtil::PRESET_USER => "user".to_string(),
        n => format!("preset {n}"),
    };
    let list: Vec<String> = qtil::presets(&presets.payload).into_iter().map(name).collect();
    println!("EQ            {} (available: {})", selected.map_or("?".into(), name), list.join(", "));
    let count = ask(dev, qtil::EQ_GET_USER_BAND_COUNT, &[])?.and_then(|f| f.payload.first().copied()).unwrap_or(0);
    if count > 0
        && let Some(f) = ask(dev, qtil::EQ_GET_USER_BANDS, &[0, count - 1])?
    {
        for b in qtil::user_bands(&f.payload).unwrap_or_default() {
            println!("  user band {}  {:>5} Hz  Q {:.2}  {:+.1} dB", b.index, b.frequency_hz, b.q(), b.gain_db());
        }
    }
    Ok(())
}

/// Drives the Controller (the GUI's code path) through reversible changes, checks that each
/// one reads back, and restores what was there before: Dolby, prompt volume, Qualcomm EQ.
fn self_test(address: u64, kind: LinkKind) -> ExitCode {
    let ctl = Controller::spawn(Some(address), || {});
    let start = Instant::now();
    // Latest state; waits until `pred` holds for a state event (or times out).
    let mut last = None;
    let mut wait = |pred: &dyn Fn(&peats::state::DeviceState) -> bool| -> Option<peats::state::DeviceState> {
        let deadline = Instant::now() + Duration::from_secs(20);
        while let Some(left) = deadline.checked_duration_since(Instant::now()) {
            match ctl.events.recv_timeout(left) {
                Ok(Event::State(s)) => {
                    let ok = pred(&s);
                    last = Some(s.clone());
                    if ok {
                        return Some(s);
                    }
                }
                Ok(Event::Connection(Connection::Disconnected)) => return None,
                Ok(other) => println!("[{:6.1}s] {other:?}", start.elapsed().as_secs_f32()),
                Err(_) => break,
            }
        }
        None
    };
    let mut failures = 0;
    let mut check = |name: &str, got: Option<peats::state::DeviceState>| {
        let t = start.elapsed().as_secs_f32();
        match got {
            Some(_) => println!("[{t:6.1}s] ok    {name}"),
            None => {
                println!("[{t:6.1}s] FAIL  {name}");
                failures += 1;
            }
        }
    };

    ctl.send(Command::Connect(kind));
    let Some(before) = wait(&|s| !s.key_mapping.is_empty() && s.has_eq() && !s.eq_bands.is_empty()) else {
        eprintln!("could not read the earbuds");
        return ExitCode::FAILURE;
    };
    let (dolby, volume, preset) = (before.dolby.unwrap_or(false), before.prompt_volume.unwrap_or(35), before.eq_selected.unwrap());
    let band0 = before.eq_bands.first().copied().expect("user EQ bands");
    println!("before: dolby={dolby} volume={volume} eq={preset} band0={:+.1} dB", band0.gain_db());

    ctl.send(Command::SetDolby(!dolby));
    check("Dolby toggled", wait(&|s| s.dolby == Some(!dolby)));
    ctl.send(Command::SetDolby(dolby));
    check("Dolby restored", wait(&|s| s.dolby == Some(dolby)));

    let other = if volume >= 50 { volume - 5 } else { volume + 5 };
    ctl.send(Command::SetPromptVolume(other));
    check("prompt volume changed", wait(&|s| s.prompt_volume == Some(other)));
    ctl.send(Command::SetPromptVolume(volume));
    check("prompt volume restored", wait(&|s| s.prompt_volume == Some(volume)));

    let gain = if band0.gain_db() == 3.0 { 1.5 } else { 3.0 };
    ctl.send(Command::SetEqPreset(qtil::PRESET_USER));
    check("EQ user set selected", wait(&|s| s.eq_selected == Some(qtil::PRESET_USER)));
    ctl.send(Command::SetEqGain(band0.index, gain));
    check("EQ band 0 changed", wait(&|s| s.eq_bands.first().is_some_and(|b| b.gain_db() == gain)));
    ctl.send(Command::SetEqGain(band0.index, band0.gain_db()));
    check("EQ band 0 restored", wait(&|s| s.eq_bands.first().is_some_and(|b| b.gain_raw == band0.gain_raw)));
    ctl.send(Command::SetEqPreset(preset));
    check("EQ preset restored", wait(&|s| s.eq_selected == Some(preset)));

    if let Some(s) = last {
        println!("after:  dolby={:?} volume={:?} eq={:?}", s.dolby, s.prompt_volume, s.eq_selected);
    }
    if failures == 0 { ExitCode::SUCCESS } else { ExitCode::FAILURE }
}

/// Measures how long the Qualcomm EQ takes before a read shows a write: selects the user set,
/// polls the selection every 50 ms, then changes band 0 and polls it; restores both.
fn eq_lag(dev: &mut Device) -> peats::Result<()> {
    let mp = qtil::FEATURE_MUSIC_PROCESSING;
    let t = Duration::from_millis(1500);
    let selected = |dev: &mut Device| -> peats::Result<Option<u8>> {
        Ok(dev.request_qtil(mp, qtil::EQ_GET_SELECTED, &[], t)?.and_then(|f| f.payload.first().copied()))
    };
    let band0 = |dev: &mut Device| -> peats::Result<Option<i16>> {
        Ok(dev.request_qtil(mp, qtil::EQ_GET_USER_BANDS, &[0, 0], t)?
            .and_then(|f| qtil::user_bands(&f.payload))
            .and_then(|b| b.first().map(|b| b.gain_raw)))
    };
    let poll = |dev: &mut Device, label: &str, read: &dyn Fn(&mut Device) -> peats::Result<Option<i16>>, want: i16| -> peats::Result<()> {
        let start = Instant::now();
        loop {
            let v = read(dev)?;
            println!("  {label} +{:4} ms: {v:?}", start.elapsed().as_millis());
            if v == Some(want) || start.elapsed() > Duration::from_secs(3) {
                return Ok(());
            }
            std::thread::sleep(Duration::from_millis(50));
        }
    };
    let old_preset = selected(dev)?.unwrap_or(0);
    let old_gain = band0(dev)?.unwrap_or(0);
    println!("before: preset {old_preset}, band0 {old_gain}");
    for (preset, gain) in [(qtil::PRESET_USER, 180i16), (old_preset, old_gain)] {
        let a = dev.request_qtil(mp, qtil::EQ_SELECT, &[preset], t)?;
        println!("select {preset}: answer {:?}", a.map(|f| hex(&f.payload)));
        poll(dev, "selected", &|d| Ok(selected(d)?.map(i16::from)), preset as i16)?;
        let mut p = vec![0, 0];
        p.extend_from_slice(&gain.to_be_bytes());
        let a = dev.request_qtil(mp, qtil::EQ_SET_USER_GAINS, &p, t)?;
        println!("gain {gain}: answer {:?}", a.map(|f| hex(&f.payload)));
        poll(dev, "band0", &band0, gain)?;
    }
    Ok(())
}

/// On one connection: read `get`, send `set 01`, then for `secs` seconds print every frame
/// that arrives and the value of `get` once a second, then send `set 00` and read `get` again.
/// For switches that do something while on (ringing, water drainage).
fn pulse(dev: &mut Device, set: u16, get: u16, secs: u64) -> peats::Result<()> {
    let t0 = Instant::now();
    let read = |dev: &mut Device| -> peats::Result<String> {
        Ok(dev.query(get)?.map_or("(no response)".into(), |f| hex(&f.payload)))
    };
    let stamp = || format!("[{:5.1}s]", t0.elapsed().as_secs_f32());
    println!("{} {get} before: {}", stamp(), read(dev)?);
    let ack = dev.request(set, &[1], Duration::from_millis(1500))?;
    println!("{} >>> {set} 01: {}", stamp(), ack.map_or("no ack".into(), |f| format!("ack {}", hex(&f.payload))));
    let end = Instant::now() + Duration::from_secs(secs);
    while Instant::now() < end {
        for f in dev.listen(Duration::from_secs(1)) {
            print_frame(&format!("{} RECV", stamp()), &f);
        }
        println!("{} {get}: {}", stamp(), read(dev)?);
    }
    let ack = dev.request(set, &[0], Duration::from_millis(1500))?;
    println!("{} >>> {set} 00: {}", stamp(), ack.map_or("no ack".into(), |f| format!("ack {}", hex(&f.payload))));
    for f in dev.listen(Duration::from_millis(1500)) {
        print_frame(&format!("{} RECV", stamp()), &f);
    }
    println!("{} {get} after: {}", stamp(), read(dev)?);
    Ok(())
}

/// Runs a fit test through the Controller (same code path as the GUI) and logs its events.
fn fit_test(address: u64, kind: LinkKind) -> ExitCode {
    let ctl = Controller::spawn(Some(address), || {});
    let start = Instant::now();
    let mut started = false;
    ctl.send(Command::Connect(kind));
    while let Ok(e) = ctl.events.recv_timeout(Duration::from_secs(60)) {
        let t = start.elapsed().as_secs_f32();
        match &e {
            Event::State(s) => println!("[{t:6.1}s] State fit_testing={} fit={:?}", s.fit_testing, s.fit),
            other => println!("[{t:6.1}s] {other:?}"),
        }
        match e {
            Event::Connection(Connection::Disconnected) => return ExitCode::FAILURE,
            Event::State(s) if !started && !s.key_mapping.is_empty() => {
                println!("[{t:6.1}s] >>> starting the fit test");
                ctl.send(Command::FitTest(true));
                started = true;
            }
            Event::State(s) if started && s.fit_testing => {}
            Event::State(s) if started && s.fit.is_some() => {
                println!(">>> result {:?}", s.fit);
                return ExitCode::SUCCESS;
            }
            _ => {}
        }
    }
    eprintln!("no result");
    ExitCode::FAILURE
}

fn scan(dev: &mut Device) -> peats::Result<()> {
    for &id in proto::AIR6_PRO_QUERIES {
        get(dev, id)?;
    }
    Ok(())
}

fn get(dev: &mut Device, id: u16) -> peats::Result<()> {
    let name = command_name(id).unwrap_or("?");
    match dev.query(id)? {
        Some(f) => println!("{id:>4} {name:<34} {}", hex(&f.payload)),
        None => println!("{id:>4} {name:<34} (no response)"),
    }
    Ok(())
}

fn anc(dev: &mut Device, mode: NoiseControl) -> peats::Result<()> {
    let before = dev.query(cmd::GET_NOISE_CANCELLATION_MODE)?.as_ref().and_then(proto::noise_control);
    println!("before: {before:?}");
    match dev.request(cmd::SET_NOISE_CANCELLATION_MODE, &[mode as u8], Duration::from_millis(1500))? {
        Some(f) => println!("set ack: {}", hex(&f.payload)),
        None => println!("set: no ack"),
    }
    std::thread::sleep(Duration::from_millis(500));
    let after = dev.query(cmd::GET_NOISE_CANCELLATION_MODE)?.as_ref().and_then(proto::noise_control);
    println!("after:  {after:?}");
    Ok(())
}

/// Generic setter: send `id` with `payload`, show any ack, then optionally read `readback`.
fn set(dev: &mut Device, id: u16, payload: &[u8], readback: Option<u16>) -> peats::Result<()> {
    if let Some(rb) = readback {
        get(dev, rb)?;
    }
    let name = command_name(id).unwrap_or("?");
    match dev.request(id, payload, Duration::from_millis(1500))? {
        Some(f) => println!("{id:>4} {name:<34} ack {}", hex(&f.payload)),
        None => println!("{id:>4} {name:<34} no ack"),
    }
    for f in std::mem::take(&mut dev.unsolicited) {
        print_frame("  OTHER", &f);
    }
    if let Some(rb) = readback {
        std::thread::sleep(Duration::from_millis(500));
        get(dev, rb)?;
    }
    Ok(())
}

/// Sends one frame with any vendor id (e.g. 0x001D for the Qualcomm GAIA v3 features) and
/// prints every frame that arrives within `wait`. Refuses the destructive vendor 0x000A ids.
fn raw(dev: &mut Device, vendor: u16, command: u16, payload: &[u8], wait: Duration) -> peats::Result<()> {
    if vendor == proto::VENDOR_DEFAULT && proto::is_destructive(command) {
        return Err(peats::Error::Msg(format!("refusing to send destructive command {command}")));
    }
    let frame = Frame { vendor, command, payload: payload.to_vec() };
    println!("send vendor=0x{vendor:04X} cmd=0x{command:04X} payload={}", hex(payload));
    dev.send(&frame)?;
    for f in dev.listen(wait) {
        print_frame("  RECV", &f);
    }
    Ok(())
}

fn parse_hex(s: &str) -> Option<Vec<u8>> {
    let s = s.trim_start_matches("0x");
    if !s.len().is_multiple_of(2) {
        return None;
    }
    (0..s.len()).step_by(2).map(|i| u8::from_str_radix(&s[i..i + 2], 16).ok()).collect()
}

fn print_frame(tag: &str, f: &Frame) {
    println!(
        "{tag} vendor=0x{:04X} cmd=0x{:04X} ({} {}) payload={}",
        f.vendor,
        f.command,
        f.id(),
        command_name(f.command).unwrap_or("?"),
        hex(&f.payload)
    );
}

fn parse_id(s: &str) -> Option<u16> {
    match s.strip_prefix("0x").or_else(|| s.strip_prefix("0X")) {
        Some(h) => u16::from_str_radix(h, 16).ok(),
        None => s.parse().ok(),
    }
}

fn parse_noise(s: &str) -> Option<NoiseControl> {
    match s {
        "off" | "0" => Some(NoiseControl::Off),
        "anc" | "1" => Some(NoiseControl::Anc),
        "transparency" | "2" => Some(NoiseControl::Transparency),
        _ => None,
    }
}

fn take_flag(args: &mut Vec<String>, flag: &str) -> bool {
    let before = args.len();
    args.retain(|a| a != flag);
    args.len() != before
}

fn usage(msg: &str) -> ExitCode {
    eprintln!("{msg}\nusage: peats-cli [--ble] [--addr XX:XX:XX:XX:XX:XX] [-v] status|scan|get <id>|anc <mode>|set <id> <hex> [<id>]|raw <vendor> <cmd> [<hex>] [<ms>]|listen <sec>|reboot ...|services|devices");
    ExitCode::from(2)
}

/// `update-check` / `update-download`: the steps the GUI's updater takes, without running the
/// installer.
fn update(download: bool) -> ExitCode {
    use peats::update::{self, Version};
    println!("this program: {}", Version::current());
    let release = match update::latest() {
        Ok(Some(r)) => r,
        Ok(None) => {
            println!("no release yet");
            return ExitCode::SUCCESS;
        }
        Err(e) => return fail(e),
    };
    let newer = release.version > Version::current();
    println!("newest release: {} ({})", release.version, if newer { "newer" } else { "not newer" });
    println!("  page      {}", release.page_url);
    println!("  installer {}", release.installer_url);
    println!("  checksum  {}", release.checksum_url);
    if download {
        match update::download(&release) {
            Ok(path) => println!("downloaded and verified: {}", path.display()),
            Err(e) => return fail(e),
        }
    }
    ExitCode::SUCCESS
}

fn fail(e: peats::Error) -> ExitCode {
    eprintln!("error: {e}");
    ExitCode::FAILURE
}
