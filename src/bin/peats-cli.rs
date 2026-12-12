//! Command-line tool for SOUNDPEATS earbuds (testing and protocol exploration).
//!
//! peats-cli [--ble|--spp] [--addr AA:BB:CC:DD:EE:FF] [--sim <model>] [-v] <verb> [args]
//!   Without --addr: the paired earbuds in use, or the first ones. --sim takes simulated ones
//!   (e.g. `--sim C30`). Without --ble or --spp: the link that suits the model. -v prints
//!   every byte.
//!
//!   status          battery, firmware and all settings of this model (default)
//!   probe           what the earbuds answer to every query: all it takes to add a model.
//!                   No Bluetooth addresses in it
//!   models          list the known models
//!   devices         list the paired SOUNDPEATS earbuds
//!   services        list the RFCOMM services of the device
//!   anc <off|anc|transparency>         set noise control
//!   reboot <multipoint|ldac|leaudio> <on|off>  change a setting that restarts the earbuds and
//!                   time the reconnection
//!   selftest        change every harmless setting and put it back (through the Controller, like
//!                   the GUI). Noise control only changes outside the case
//!   fit             run a fit test (plays a test tone: wear the earbuds)
//!
//! Only for earbuds with SOUNDPEATS' own protocol:
//!   scan            send every read-only query and print the raw answers one by one
//!   get <id>        send one query (decimal or 0x hex id)
//!   set <id> <hex> [<readback id>]     send a setter (payload in hex), optionally read a value before/after
//!   listen <sec>    print frames the earbuds send on their own
//!   raw <vendor> <cmd> [<hex>|-] [<ms>]  send any frame (e.g. vendor 0x001D = Qualcomm GAIA v3)
//!                   and print what arrives within <ms> (default 1500)
//!   pulse <set> <get> [<sec>]  send <set> 01, watch <get> for <sec> s (default 5), send <set> 00
//!   eqlag           time how long the Qualcomm EQ takes to show a change
//!
//!   update-check    show the newest release on GitHub (`SOUNDPEATS_UPDATE_URL` replaces the API address)
//!   update-download download the newest release's installer and check its SHA-256 (does not run it)

use std::process::ExitCode;
use std::time::{Duration, Instant};

use peats::controller::{Command, Connection, Controller, Event};
use peats::device::Device;
use peats::driver::{Connector, Earbuds};
use peats::feature::{self, Level, NoiseControl, RUNNING, Setting, Switch};
use peats::link::{LinkChoice, LinkKind};
use peats::model::{self, Family, Model};
use peats::proto::{self, Frame, cmd, command_name, hex, qtil};
use peats::sim::{self, Simulator};
use peats::state::DeviceState;
use peats::transport::{self, Bluetooth};
use peats::{format_address, report};

fn main() -> ExitCode {
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    let link = match (take_flag(&mut args, "--ble"), take_flag(&mut args, "--spp")) {
        (true, _) => LinkChoice::Only(LinkKind::Ble),
        (_, true) => LinkChoice::Only(LinkKind::Spp),
        _ => LinkChoice::Auto,
    };
    let verbose = take_flag(&mut args, "-v");
    let (address, simulated) = match (take_value(&mut args, "--addr"), take_value(&mut args, "--sim")) {
        (Ok(a), Ok(s)) => (a, s),
        (Err(e), _) | (_, Err(e)) => return usage(&e),
    };
    let verb = if args.is_empty() { "status".to_string() } else { args.remove(0) };

    match verb.as_str() {
        "update-check" => return update(false),
        "update-download" => return update(true),
        "models" => {
            for (chip, models) in model::MODELS {
                for (code, name) in *models {
                    println!("{name:<16} {:<10} {code}", format!("{chip:?}"));
                }
            }
            return ExitCode::SUCCESS;
        }
        _ => {}
    }

    let connector: Box<dyn Connector> = match simulated {
        Some(name) => match sim::find(&name) {
            Some(m) => {
                let mut s = Simulator::new(&[m]);
                s.trace = verbose;
                Box::new(s)
            }
            None => {
                let names: Vec<&str> = sim::MODELS.iter().map(|m| m.name).collect();
                return usage(&format!("no simulated {name}; there are: {}", names.join(", ")));
            }
        },
        None => {
            let mut b = Bluetooth::default();
            b.trace |= verbose;
            if let Some(a) = address {
                let Ok(a) = u64::from_str_radix(&a.replace(':', ""), 16) else { return usage("bad --addr") };
                match transport::earbuds_at(a) {
                    Ok(e) => b.only = Some(e),
                    Err(e) => return fail(e),
                }
            }
            Box::new(b)
        }
    };
    let list = match connector.earbuds() {
        Ok(list) => list,
        Err(e) if e.is_bluetooth_off() => {
            eprintln!("Bluetooth is switched off in the Windows settings ({e})");
            return ExitCode::FAILURE;
        }
        Err(e) => return fail(e),
    };
    let Some(earbuds) = list.first() else {
        eprintln!("no paired SOUNDPEATS earbuds (pair them in the Windows settings, or pass --addr)");
        return ExitCode::FAILURE;
    };
    if verb == "devices" {
        for e in &list {
            println!("{}  {}{}", format_address(e.address), e.name, if e.connected { "  (connected)" } else { "" });
        }
        return ExitCode::SUCCESS;
    }
    if verbose {
        eprintln!("device {} {}", format_address(earbuds.address), earbuds.name);
    }

    let result = match verb.as_str() {
        "status" => status(connector.as_ref(), earbuds, link),
        "probe" => probe(connector.as_ref(), earbuds, link),
        "services" => transport::rfcomm_services(earbuds.address).map(|list| {
            for (uuid, name) in list {
                println!("{uuid:?}  {name}");
            }
        }),
        "anc" => match args.first().and_then(|s| parse_noise(s)) {
            Some(mode) => anc(connector.as_ref(), earbuds, link, mode),
            None => return usage("anc <off|anc|transparency>"),
        },
        "reboot" => {
            let switch = match args.first().map(String::as_str) {
                Some("multipoint") => Some(Switch::Multipoint),
                Some("ldac") => Some(Switch::Ldac),
                Some("leaudio") => Some(Switch::LeAudio),
                _ => None,
            };
            let on = match args.get(1).map(String::as_str) {
                Some("on") => Some(true),
                Some("off") => Some(false),
                _ => None,
            };
            match (switch, on) {
                (Some(s), Some(on)) => return reboot_test(Session::start(connector, link), Setting::Switch(s, on)),
                _ => return usage("reboot <multipoint|ldac|leaudio> <on|off>"),
            }
        }
        "selftest" => return self_test(Session::start(connector, link)),
        "fit" => return fit_test(Session::start(connector, link)),
        _ => {
            let command = match Frames::parse(&verb, &args) {
                Ok(c) => c,
                Err(e) => return usage(&e),
            };
            if Model::from_name(&earbuds.name).family != Family::Soundpeats {
                eprintln!("{} speaks another protocol: use status, probe or selftest", earbuds.name);
                return ExitCode::FAILURE;
            }
            connector.open_device(earbuds, link).and_then(|mut dev| {
                println!("connected via {:?}", dev.kind());
                let result = command.run(&mut dev);
                for f in std::mem::take(&mut dev.unsolicited) {
                    print_frame("OTHER", &f);
                }
                result
            })
        }
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => fail(e),
    }
}

// --- Any earbuds -------------------------------------------------------------------------------

fn status(connector: &dyn Connector, earbuds: &Earbuds, link: LinkChoice) -> peats::Result<()> {
    let mut driver = connector.open(earbuds, link)?;
    driver.read_all(&mut |_, _| {})?;
    let (m, s) = (driver.model(), driver.state());
    let chip = m.chip.map_or("unknown chip".into(), |c| format!("{c:?}"));
    println!("{:<14} {}, {chip}, {:?} protocol, {:?} link", "model", m.name, m.family, driver.link());
    if let Some(f) = &s.firmware {
        println!("{:<14} {} ({}), raw \"{}\"", "firmware", f.version, f.code, f.raw);
    }
    let percent = |p: Option<u8>| p.map_or("?".into(), |p| format!("{p}%"));
    println!("{:<14} L {}  R {}  case {}", "battery", percent(s.battery.left), percent(s.battery.right), percent(s.battery.case));
    if let Some(mode) = s.noise_control {
        println!("{:<14} {mode:?}", "noise control");
    }
    for (label, list) in [("ANC scenes", &s.anc_scenes), ("transparency", &s.transparency_scenes)] {
        if !list.is_empty() {
            let list: Vec<String> = list.iter().map(|&(id, on)| format!("0x{id:02X}{}", if on { "*" } else { "" })).collect();
            println!("{label:<14} {}", list.join(" "));
        }
    }
    for switch in Switch::ALL {
        if let Some(on) = s.switch(switch) {
            println!("{:<14} {}", format!("{switch:?}"), if on { "on" } else { "off" });
        }
    }
    for level in Level::ALL {
        if let Some(value) = s.level(level) {
            println!("{:<14} {value}", format!("{level:?}"));
        }
    }
    if s.fit_test {
        println!("{:<14} yes", "fit test");
    }
    if !s.key_mapping.is_empty() {
        println!("touch controls");
        for &(gesture, action) in &s.key_mapping {
            println!("  {:<14} -> {}", feature::gesture_name(gesture), feature::action_name(action));
        }
    }
    if let Some(selected) = s.eq_selected {
        let name = |p: u8| match p {
            qtil::PRESET_OFF => "off".to_string(),
            qtil::PRESET_USER => "user".to_string(),
            n => format!("preset {n}"),
        };
        let list: Vec<String> = s.eq_presets.iter().map(|&p| name(p)).collect();
        println!("{:<14} {} (available: {})", "EQ", name(selected), list.join(", "));
        for b in &s.eq_bands {
            println!("  user band {}  {:>5} Hz  Q {:.2}  {:+.1} dB", b.index, b.frequency_hz, b.q(), b.gain_db());
        }
    }
    Ok(())
}

fn probe(connector: &dyn Connector, earbuds: &Earbuds, link: LinkChoice) -> peats::Result<()> {
    let mut driver = connector.open(earbuds, link)?;
    driver.read_all(&mut |_, _| {})?;
    print!("{}", report::write(driver.as_mut())?);
    Ok(())
}

fn anc(connector: &dyn Connector, earbuds: &Earbuds, link: LinkChoice, mode: NoiseControl) -> peats::Result<()> {
    let mut driver = connector.open(earbuds, link)?;
    driver.read_all(&mut |_, _| {})?;
    println!("before: {:?}", driver.state().noise_control);
    driver.set(&Setting::NoiseControl(mode))?;
    println!("after:  {:?}", driver.state().noise_control);
    Ok(())
}

/// The Controller as the GUI uses it, with every event but the states printed as it comes.
struct Session {
    ctl: Controller,
    start: Instant,
    state: DeviceState,
}

impl Session {
    fn start(connector: Box<dyn Connector>, link: LinkChoice) -> Session {
        let ctl = Controller::spawn(connector, || {});
        ctl.send(Command::Connect { address: None, link });
        Session { ctl, start: Instant::now(), state: DeviceState::default() }
    }

    fn log(&self, text: &str) {
        println!("[{:6.1}s] {text}", self.start.elapsed().as_secs_f32());
    }

    /// Waits until `done` likes an event; false if that does not happen in time or the
    /// connection fails.
    fn wait(&mut self, seconds: u64, done: impl Fn(&DeviceState, &Event) -> bool) -> bool {
        let deadline = Instant::now() + Duration::from_secs(seconds);
        while let Some(e) = self.ctl.event(deadline.saturating_duration_since(Instant::now())) {
            match &e {
                Event::State(s) => self.state = s.clone(),
                Event::Earbuds { list, current } => self.log(&format!("using {}", list[*current].name)),
                Event::Report(_) => {}
                other => self.log(&format!("{other:?}")),
            }
            if done(&self.state, &e) {
                return true;
            }
            if matches!(e, Event::Connection(Connection::Disconnected)) {
                return false;
            }
        }
        false
    }

    fn connected(&mut self, seconds: u64) -> bool {
        // The last part of the state comes right after the connection.
        self.wait(seconds, |_, e| matches!(e, Event::Connection(Connection::Connected(_))))
            && self.wait(10, |_, e| matches!(e, Event::State(_)))
    }
}

/// Sends a setting that restarts the earbuds and logs every event until the Controller has
/// connected again.
fn reboot_test(mut s: Session, setting: Setting) -> ExitCode {
    if !s.connected(60) {
        eprintln!("initial connection failed");
        return ExitCode::FAILURE;
    }
    s.log(&format!(">>> sending {setting:?}"));
    s.ctl.send(Command::Set(setting));
    // The controller first reports the link as going away, then connects again.
    if !s.wait(10, |_, e| matches!(e, Event::Connection(Connection::Connecting))) {
        eprintln!("the controller did not start waiting for the restart");
        return ExitCode::FAILURE;
    }
    let sent = Instant::now();
    if !s.connected(90) {
        eprintln!("did not come back within 90 s");
        return ExitCode::FAILURE;
    }
    println!(">>> back after {:.1} s", sent.elapsed().as_secs_f32());
    if s.state.shows(&setting) { ExitCode::SUCCESS } else { fail(peats::Error::Msg("the setting did not change".into())) }
}

/// Settings that can be changed without anybody noticing much: `(something else, as it is)`.
/// Not here: what restarts the earbuds or makes noise, the prompt language (see
/// `Model::voice_languages`), and changes of the EQ outside the user preset.
fn harmless(s: &DeviceState) -> Vec<(Setting, Setting)> {
    let mut out = Vec::new();
    let restart = [Switch::Multipoint, Switch::Ldac, Switch::LeAudio];
    for switch in Switch::ALL.into_iter().filter(|w| !restart.contains(w) && !RUNNING.contains(w)) {
        if let Some(on) = s.switch(switch) {
            out.push((Setting::Switch(switch, !on), Setting::Switch(switch, on)));
        }
    }
    let near = |value: u8, step: u8| if value >= 50 + step { value - step } else { value + step };
    for (level, other) in [
        (Level::PromptVolume, near(s.level(Level::PromptVolume).unwrap_or(0), 5)),
        (Level::VolumeLimit, if s.level(Level::VolumeLimit) == Some(90) { 100 } else { 90 }),
        (Level::Balance, near(s.level(Level::Balance).unwrap_or(0), 2)),
        (Level::AutoPowerOff, if s.level(Level::AutoPowerOff) == Some(30) { 60 } else { 30 }),
    ] {
        if let Some(value) = s.level(level) {
            out.push((Setting::Level(level, other), Setting::Level(level, value)));
        }
    }
    if let Some(&(gesture, action)) = s.key_mapping.first() {
        let other = if action == 1 { 2 } else { 1 };
        out.push((Setting::KeyMapping(gesture, other), Setting::KeyMapping(gesture, action)));
    }
    if let Some(mode) = s.noise_control {
        let other = if mode == NoiseControl::Transparency { NoiseControl::Off } else { NoiseControl::Transparency };
        out.push((Setting::NoiseControl(other), Setting::NoiseControl(mode)));
    }
    if let (Some(preset), Some(band)) = (s.eq_selected, s.eq_bands.first()) {
        let gain = if band.gain_db() == 3.0 { 1.5 } else { 3.0 };
        out.push((Setting::EqGain(band.index, gain), Setting::EqGain(band.index, band.gain_db())));
        let other = if preset == qtil::PRESET_USER { qtil::PRESET_OFF } else { qtil::PRESET_USER };
        out.push((Setting::EqPreset(other), Setting::EqPreset(preset)));
    }
    out
}

/// Makes reversible changes, checks that each one reads back, and restores what was there.
fn self_test(mut s: Session) -> ExitCode {
    if !s.connected(60) {
        eprintln!("could not read the earbuds");
        return ExitCode::FAILURE;
    }
    let mut failures = 0;
    for (change, restore) in harmless(&s.state) {
        for (what, setting) in [("change", change), ("restore", restore)] {
            s.ctl.send(Command::Set(setting));
            // The controller reports the state after every setting, taken or not.
            let ok = s.wait(20, |_, e| matches!(e, Event::State(_)))
                && (s.state.shows(&setting) || s.wait(3, |state, _| state.shows(&setting)));
            s.log(&format!("{} {what:<8} {setting:?}", if ok { "ok  " } else { "FAIL" }));
            failures += u32::from(!ok);
        }
    }
    println!("{failures} failures");
    if failures == 0 { ExitCode::SUCCESS } else { ExitCode::FAILURE }
}

fn fit_test(mut s: Session) -> ExitCode {
    if !s.connected(60) || !s.state.fit_test {
        eprintln!("not connected, or this model has no fit test");
        return ExitCode::FAILURE;
    }
    s.log(">>> starting the fit test");
    s.ctl.send(Command::FitTest(true));
    let done = s.wait(20, |state, _| state.fit_testing) && s.wait(60, |state, _| !state.fit_testing);
    match s.state.fit {
        Some((left, right)) if done => {
            println!(">>> left {left:?}, right {right:?}");
            ExitCode::SUCCESS
        }
        _ => {
            eprintln!("no result");
            ExitCode::FAILURE
        }
    }
}

// --- Frames --------------------------------------------------------------------------------------

/// What to do on the level of single frames.
enum Frames {
    Scan,
    Get(u16),
    Set { id: u16, payload: Vec<u8>, readback: Option<u16> },
    Listen(u64),
    Raw { frame: Frame, wait: Duration },
    Pulse { set: u16, get: u16, seconds: u64 },
    EqLag,
}

const ANSWER: Duration = Duration::from_millis(1500);

impl Frames {
    fn parse(verb: &str, args: &[String]) -> Result<Frames, String> {
        let id = |i: usize| args.get(i).and_then(|s| parse_id(s));
        let number = |i: usize, default: u64| args.get(i).and_then(|s| s.parse().ok()).unwrap_or(default);
        Ok(match verb {
            "scan" => Frames::Scan,
            "get" => Frames::Get(id(0).ok_or("get <id>")?),
            "set" => match (id(0), args.get(1).and_then(|s| parse_hex(s))) {
                (Some(set), Some(payload)) => Frames::Set { id: set, payload, readback: id(2) },
                _ => return Err("set <id> <hex payload> [<readback id>]".into()),
            },
            "listen" => Frames::Listen(number(0, 10)),
            "raw" => {
                let payload = match args.get(2).map(String::as_str) {
                    None | Some("-") => Some(Vec::new()),
                    Some(s) => parse_hex(s),
                };
                match (id(0), id(1), payload) {
                    (Some(vendor), Some(command), Some(payload)) => {
                        Frames::Raw { frame: Frame { vendor, command, payload }, wait: Duration::from_millis(number(3, 1500)) }
                    }
                    _ => return Err("raw <vendor> <command> [<hex payload>|-] [<wait ms>]".into()),
                }
            }
            "pulse" => match (id(0), id(1)) {
                (Some(set), Some(get)) => Frames::Pulse { set, get, seconds: number(2, 5) },
                _ => return Err("pulse <set id> <get id> [<seconds>]".into()),
            },
            "eqlag" => Frames::EqLag,
            other => return Err(format!("unknown verb {other}")),
        })
    }

    fn run(self, dev: &mut Device) -> peats::Result<()> {
        match self {
            Frames::Scan => {
                for &id in [cmd::GET_FIRMWARE_VERSION].iter().chain(proto::QUERIES).chain(proto::EXTRA_QUERIES) {
                    get(dev, id)?;
                }
                Ok(())
            }
            Frames::Get(id) => get(dev, id),
            Frames::Set { id, payload, readback } => set(dev, id, &payload, readback),
            Frames::Listen(seconds) => {
                println!("listening for {seconds} s ...");
                for f in dev.listen(Duration::from_secs(seconds)) {
                    print_frame("FRAME", &f);
                }
                Ok(())
            }
            Frames::Raw { frame, wait } => {
                println!("send vendor=0x{:04X} cmd=0x{:04X} payload={}", frame.vendor, frame.command, hex(&frame.payload));
                dev.send(&frame)?;
                for f in dev.listen(wait) {
                    print_frame("  RECV", &f);
                }
                Ok(())
            }
            Frames::Pulse { set, get, seconds } => pulse(dev, set, get, seconds),
            Frames::EqLag => eq_lag(dev),
        }
    }
}

fn get(dev: &mut Device, id: u16) -> peats::Result<()> {
    let name = command_name(id).unwrap_or("?");
    match dev.query(id)? {
        Some(f) => println!("{id:>4} {name:<34} {}", hex(&f.payload)),
        None => println!("{id:>4} {name:<34} (no response)"),
    }
    Ok(())
}

/// Generic setter: send `id` with `payload`, show any ack, then optionally read `readback`.
fn set(dev: &mut Device, id: u16, payload: &[u8], readback: Option<u16>) -> peats::Result<()> {
    if let Some(rb) = readback {
        get(dev, rb)?;
    }
    let name = command_name(id).unwrap_or("?");
    match dev.request(id, payload, ANSWER)? {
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
    let ack = dev.request(set, &[1], ANSWER)?;
    println!("{} >>> {set} 01: {}", stamp(), ack.map_or("no ack".into(), |f| format!("ack {}", hex(&f.payload))));
    let end = Instant::now() + Duration::from_secs(secs);
    while Instant::now() < end {
        for f in dev.listen(Duration::from_secs(1)) {
            print_frame(&format!("{} RECV", stamp()), &f);
        }
        println!("{} {get}: {}", stamp(), read(dev)?);
    }
    let ack = dev.request(set, &[0], ANSWER)?;
    println!("{} >>> {set} 00: {}", stamp(), ack.map_or("no ack".into(), |f| format!("ack {}", hex(&f.payload))));
    for f in dev.listen(ANSWER) {
        print_frame(&format!("{} RECV", stamp()), &f);
    }
    println!("{} {get} after: {}", stamp(), read(dev)?);
    Ok(())
}

/// Measures how long the Qualcomm EQ takes before a read shows a write: selects the user set,
/// polls the selection every 50 ms, then changes band 0 and polls it; restores both.
fn eq_lag(dev: &mut Device) -> peats::Result<()> {
    let mp = qtil::FEATURE_MUSIC_PROCESSING;
    let selected = |dev: &mut Device| -> peats::Result<Option<u8>> {
        Ok(dev.request_qtil(mp, qtil::EQ_GET_SELECTED, &[])?.and_then(|f| f.payload.first().copied()))
    };
    let band0 = |dev: &mut Device| -> peats::Result<Option<i16>> {
        Ok(dev.request_qtil(mp, qtil::EQ_GET_USER_BANDS, &[0, 0])?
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
    let (Some(old_preset), Some(old_gain)) = (selected(dev)?, band0(dev)?) else {
        println!("no Qualcomm EQ");
        return Ok(());
    };
    println!("before: preset {old_preset}, band0 {old_gain}");
    for (preset, gain) in [(qtil::PRESET_USER, 180i16), (old_preset, old_gain)] {
        let a = dev.request_qtil(mp, qtil::EQ_SELECT, &[preset])?;
        println!("select {preset}: answer {:?}", a.map(|f| hex(&f.payload)));
        poll(dev, "selected", &|d| Ok(selected(d)?.map(i16::from)), preset as i16)?;
        let mut p = vec![0, 0];
        p.extend_from_slice(&gain.to_be_bytes());
        let a = dev.request_qtil(mp, qtil::EQ_SET_USER_GAINS, &p)?;
        println!("gain {gain}: answer {:?}", a.map(|f| hex(&f.payload)));
        poll(dev, "band0", &band0, gain)?;
    }
    Ok(())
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

// --- Updates ---------------------------------------------------------------------------------------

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

// --- Arguments ---------------------------------------------------------------------------------------

fn take_flag(args: &mut Vec<String>, flag: &str) -> bool {
    let before = args.len();
    args.retain(|a| a != flag);
    args.len() != before
}

fn take_value(args: &mut Vec<String>, flag: &str) -> Result<Option<String>, String> {
    let Some(i) = args.iter().position(|a| a == flag) else { return Ok(None) };
    if i + 1 >= args.len() {
        return Err(format!("{flag} needs a value"));
    }
    Ok(args.drain(i..=i + 1).nth(1))
}

fn parse_hex(s: &str) -> Option<Vec<u8>> {
    let s = s.trim_start_matches("0x");
    if !s.is_ascii() || !s.len().is_multiple_of(2) {
        return None;
    }
    (0..s.len()).step_by(2).map(|i| u8::from_str_radix(&s[i..i + 2], 16).ok()).collect()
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

fn usage(msg: &str) -> ExitCode {
    eprintln!(
        "{msg}\nusage: peats-cli [--ble|--spp] [--addr XX:XX:XX:XX:XX:XX] [--sim <model>] [-v] \
         status|probe|models|devices|services|anc <mode>|reboot <setting> <on|off>|selftest|fit|\
         scan|get <id>|set <id> <hex> [<id>]|listen <sec>|raw <vendor> <cmd> [<hex>] [<ms>]|pulse <set> <get> [<sec>]|eqlag"
    );
    ExitCode::from(2)
}

fn fail(e: peats::Error) -> ExitCode {
    eprintln!("error: {e}");
    ExitCode::FAILURE
}
