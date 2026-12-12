//! Drivers and controller against simulated earbuds of several models (see `peats::sim`).

use std::time::{Duration, Instant};

use peats::controller::{Command, Connection, Controller, Event};
use peats::driver::{Connector, Driver};
use peats::feature::{Fit, Level, MODE_MOVIE, NoiseControl, Setting, Switch};
use peats::link::{LinkChoice, LinkKind};
use peats::model::Chip;
use peats::proto::{self, cmd, qtil};
use peats::sim::{self, Simulator};
use peats::state::DeviceState;

/// Connects to one simulated model and reads everything.
fn connect(name: &str) -> (Simulator, Box<dyn Driver>) {
    connect_over(name, LinkChoice::Auto)
}

fn connect_over(name: &str, link: LinkChoice) -> (Simulator, Box<dyn Driver>) {
    let sim = Simulator::new(&[sim::find(name).expect("a simulated model")]);
    let mut driver = sim.open(&sim.earbuds().unwrap()[0], link).expect("open");
    driver.read_all(&mut |_, _| {}).expect("read");
    (sim, driver)
}

fn switches(s: &DeviceState) -> Vec<Switch> {
    Switch::ALL.into_iter().filter(|&w| s.switch(w).is_some()).collect()
}

fn levels(s: &DeviceState) -> Vec<Level> {
    Level::ALL.into_iter().filter(|&l| s.level(l).is_some()).collect()
}

// --- What each model has --------------------------------------------------------------------

#[test]
fn air6_pro() {
    let (_, d) = connect("Air6 Pro");
    let s = d.state();
    assert_eq!(d.link(), LinkKind::Ble);
    assert_eq!(s.firmware.as_ref().unwrap().code, "S27");
    assert_eq!((s.battery.left, s.battery.right, s.battery.case), (Some(80), Some(90), Some(35)));
    assert_eq!(s.noise_control, Some(NoiseControl::Anc));
    assert_eq!(s.active_anc_scene(), Some(0x11));
    assert_eq!(s.anc_scenes.len(), 5);
    assert_eq!(s.active_transparency_scene(), Some(2));
    use Switch::*;
    assert_eq!(
        switches(s),
        [GameMode, Dolby, WearDetection, TouchControls, Multipoint, Ldac, LeAudio, Drainage, RingLeft, RingRight]
    );
    use Level::*;
    assert_eq!(levels(s), [PromptVolume, VolumeLimit, Balance, AutoPowerOff, VoiceLanguage]);
    assert_eq!(s.switch(TouchControls), Some(true));
    assert_eq!(s.key_mapping.len(), 8);
    assert!(s.has_eq() && s.eq_bands.len() == 5 && s.fit_test);
}

#[test]
fn h3_answers_for_le_audio_but_does_not_have_it() {
    let (_, d) = connect("H3");
    assert_eq!(d.state().switch(Switch::LeAudio), None);
    assert_eq!(d.state().switch(Switch::Ldac), Some(true));
    assert!(d.model().ldac_or_multipoint());
    assert!(d.state().has_eq() && d.state().fit_test);
    assert_eq!(d.state().level(Level::VoiceLanguage), None, "languages only where they were tried");
}

#[test]
fn c30_sends_no_status_bytes() {
    let (sim, d) = connect("C30");
    let s = d.state();
    assert_eq!(d.link(), LinkKind::Spp);
    assert_eq!(s.firmware.as_ref().unwrap().version, "v0.7.5");
    assert_eq!(s.active_anc_scene(), Some(0x11));
    assert!(s.transparency_scenes.is_empty());
    assert_eq!(s.key_mapping[0], (1, 2));
    assert_eq!(s.switch(Switch::AdaptiveNoise), Some(false));
    assert_eq!(s.switch(Switch::MovieMode), Some(false));
    assert!(s.fit_test && !s.has_eq());
    // Qualcomm's commands only go to Qualcomm models.
    assert!(sim.received(0).iter().all(|(id, _)| (0x0300..0x0400).contains(id)));
}

#[test]
fn open_earbuds_have_no_noise_control() {
    let (_, d) = connect("POP Clip2");
    let s = d.state();
    assert_eq!(s.noise_control, None);
    assert!(s.anc_scenes.is_empty());
    assert_eq!(s.switch(Switch::TouchControls), None, "its answer has no value");
    assert_eq!(s.switch(Switch::SpatialAudio), Some(true));
    assert_eq!(s.level(Level::SpatialMode), Some(MODE_MOVIE));
    assert_eq!(s.switch(Switch::Privacy), Some(false));
    assert_eq!(s.level(Level::AutoPowerOff), Some(0));
    assert!(!s.fit_test);

    let (_, d) = connect("Clip1");
    assert_eq!(d.state().key_mapping, [(3, 4), (4, 3), (5, 5), (6, 6)]);
    assert_eq!(d.state().switch(Switch::FallDetection), Some(false));
}

#[test]
fn t3_pro_with_one_earbud_away() {
    let (_, d) = connect("T3 Pro");
    let s = d.state();
    assert_eq!((s.battery.left, s.battery.right), (Some(80), None));
    assert_eq!(s.noise_control, Some(NoiseControl::Off));
    assert!(s.anc_scenes.is_empty());
    assert_eq!(s.switch(Switch::Light), Some(true));
    assert_eq!(s.level(Level::PanoramicSound), Some(0));
    assert_eq!(s.switch(Switch::RingLeft), None);
}

#[test]
fn capsule3_pro_speaks_qcy() {
    let (_, d) = connect("Capsule3");
    let s = d.state();
    assert_eq!(s.firmware.as_ref().unwrap().code, "SPTS04");
    assert_eq!((s.battery.left, s.battery.right, s.battery.case), (Some(99), Some(100), Some(40)));
    assert_eq!(s.noise_control, Some(NoiseControl::Off));
    assert_eq!(switches(s), [Switch::GameMode, Switch::TouchControls, Switch::Multipoint, Switch::Ldac]);
    assert_eq!(s.switch(Switch::TouchControls), Some(true));
    assert_eq!((s.switch(Switch::Multipoint), s.switch(Switch::Ldac)), (Some(true), Some(false)));
    assert_eq!(s.key_mapping.len(), 8);
    assert!(levels(s).is_empty() && !s.has_eq() && !s.fit_test);
}

// --- Changing settings ----------------------------------------------------------------------

#[test]
fn every_setting_a_model_has_can_be_changed() {
    for m in sim::MODELS {
        let (_, mut d) = connect(m.name);
        let before = d.state().clone();
        let mut settings = Vec::new();
        for s in switches(&before).into_iter().filter(|&s| !d.model().restarts_after(s)) {
            let on = before.switch(s).unwrap();
            settings.extend([Setting::Switch(s, !on), Setting::Switch(s, on)]);
        }
        for (l, value) in [
            (Level::PromptVolume, 55),
            (Level::VolumeLimit, 80),
            (Level::Balance, 40),
            (Level::AutoPowerOff, 30),
            (Level::PanoramicSound, 2),
            (Level::VoiceLanguage, 3),
        ] {
            if before.level(l).is_some() {
                settings.push(Setting::Level(l, value));
            }
        }
        if before.noise_control.is_some() {
            settings.extend(NoiseControl::COMMON.map(Setting::NoiseControl));
        }
        settings.extend(before.anc_scenes.iter().map(|s| Setting::AncScene(s.0)));
        settings.extend(before.transparency_scenes.iter().map(|s| Setting::TransparencyScene(s.0)));
        settings.extend(before.key_mapping.iter().map(|k| Setting::KeyMapping(k.0, 8)));
        if before.has_eq() {
            settings.extend([Setting::EqPreset(qtil::PRESET_USER), Setting::EqGain(0, 3.0), Setting::EqGain(4, -1.5)]);
        }
        for setting in settings {
            assert_eq!(d.set(&setting).unwrap(), None, "{}: {setting:?}", m.name);
            assert!(d.state().shows(&setting), "{}: {setting:?}", m.name);
        }
    }
}

#[test]
fn effects_tell_their_mode_once_they_are_on() {
    let (_, mut d) = connect("Clip1");
    assert_eq!(d.state().level(Level::DolbyMode), None);
    d.set(&Setting::Switch(Switch::Dolby, true)).unwrap();
    assert_eq!(d.state().level(Level::DolbyMode), Some(1));
    d.set(&Setting::Level(Level::DolbyMode, MODE_MOVIE)).unwrap();
    assert_eq!((d.state().switch(Switch::Dolby), d.state().level(Level::DolbyMode)), (Some(true), Some(MODE_MOVIE)));
}

#[test]
fn old_models_take_the_touch_setting_the_other_way_round() {
    let sim = Simulator::new(&[sim::find("T3 Pro").unwrap()]);
    sim.set_answer(0, cmd::GET_FIRMWARE_VERSION, b"OPERA05_20230401_V1.2");
    let mut d = sim.open(&sim.earbuds().unwrap()[0], LinkChoice::Auto).unwrap();
    d.read_all(&mut |_, _| {}).unwrap();
    // 0 is "off" here, not "not disabled".
    assert_eq!(d.state().switch(Switch::TouchControls), Some(false));
    d.set(&Setting::Switch(Switch::TouchControls, true)).unwrap();
    assert_eq!(d.state().switch(Switch::TouchControls), Some(true));
    assert!(sim.received(0).contains(&(cmd::SET_TOUCH_DISABLE, vec![1])));
}

#[test]
fn a_change_is_sent_once() {
    // Asks for something the earbuds refuse: they keep what they had.
    let (sim, mut d) = connect("C30");
    sim.set_answer(0, cmd::GET_GAME_MODE_STATUS, &[0]);
    d.set(&Setting::Switch(Switch::GameMode, true)).unwrap();
    assert!(!d.state().shows(&Setting::Switch(Switch::GameMode, true)));
    assert_eq!(sim.received(0).iter().filter(|r| r.0 == cmd::SET_GAME_MODE).count(), 1);
}

#[test]
fn what_stops_by_itself_is_noticed() {
    let (sim, mut d) = connect("C30");
    d.set(&Setting::Switch(Switch::Drainage, true)).unwrap();
    assert_eq!(d.state().switch(Switch::Drainage), Some(true));
    sim.set_answer(0, cmd::GET_WATER_DRAINAGE_STATUS, &[0, 0]);
    let start = Instant::now();
    while d.state().switch(Switch::Drainage) == Some(true) && start.elapsed() < Duration::from_secs(5) {
        d.listen(Duration::from_millis(10)).unwrap();
    }
    assert_eq!(d.state().switch(Switch::Drainage), Some(false));
}

#[test]
fn effects_that_push_each_other_out_are_read_again() {
    let (sim, mut d) = connect("POP Clip2");
    assert_eq!(d.state().switch(Switch::SpatialAudio), Some(true));
    // The earbuds end spatial audio without a word.
    sim.set_answer(0, cmd::GET_SPACE_STATUS, &[0, 0]);
    d.set(&Setting::Switch(Switch::MovieMode, true)).unwrap();
    assert_eq!(d.state().switch(Switch::MovieMode), Some(true));
    assert_eq!(d.state().switch(Switch::SpatialAudio), Some(false));
}

// --- Links ------------------------------------------------------------------------------------

#[test]
fn every_link_works_for_every_chip() {
    for name in ["Air6 Pro", "C30"] {
        for kind in [LinkKind::Spp, LinkKind::Ble] {
            let (_, d) = connect_over(name, LinkChoice::Only(kind));
            assert_eq!(d.link(), kind);
            assert!(d.state().noise_control.is_some(), "{name} over {kind:?}");
        }
    }
}

#[test]
fn unknown_models_find_out_how_to_talk_over_le() {
    let cases = [("H3", &b"\0S98_20270101_v0.0.1"[..], Some(Chip::Qualcomm)), ("C30", b"S99_20270101_v0.0.1", None)];
    for (name, code, chip) in cases {
        let sim = Simulator::new(&[sim::find(name).unwrap()]);
        sim.set_answer(0, cmd::GET_FIRMWARE_VERSION, code);
        let mut earbuds = sim.earbuds().unwrap().remove(0);
        earbuds.name = "SOUNDPEATS Next".into();
        let mut d = sim.open(&earbuds, LinkChoice::Only(LinkKind::Ble)).unwrap();
        d.read_all(&mut |_, _| {}).unwrap();
        assert_eq!(d.model().chip, chip);
        assert!(d.state().noise_control.is_some(), "{name}");
        assert_eq!(d.state().has_eq(), chip.is_some(), "{name}");
    }
}

#[test]
fn private_and_risky_queries_are_never_sent() {
    for m in sim::MODELS {
        let (sim, mut d) = connect(m.name);
        let text = peats::report::write(d.as_mut()).unwrap();
        assert!(text.contains(&d.state().firmware.as_ref().unwrap().raw), "{text}");
        assert!(!text.contains("02:00") && !text.contains("020000"), "no address: {text}");
        for (id, payload) in sim.received(0) {
            let known = proto::QUERIES.contains(&id) || proto::EXTRA_QUERIES.contains(&id) || id == cmd::GET_FIRMWARE_VERSION;
            let gaia = !(0x0300..0x0400).contains(&id);
            assert!((known && payload.is_empty()) || gaia, "{}: {id:04X}", m.name);
        }
    }
}

// --- Controller -------------------------------------------------------------------------------

struct Session {
    ctl: Controller,
    state: DeviceState,
    connection: Connection,
}

impl Session {
    fn start(sim: &Simulator, address: Option<u64>) -> Session {
        let ctl = Controller::spawn(Box::new(sim.share()), || {});
        ctl.send(Command::Connect { address, link: LinkChoice::Auto });
        Session { ctl, state: DeviceState::default(), connection: Connection::Disconnected }
    }

    /// Takes in events until `done`; panics after ten seconds.
    fn until(&mut self, what: &str, mut done: impl FnMut(&Session, &Event) -> bool) {
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            let left = deadline.saturating_duration_since(Instant::now());
            let Some(e) = self.ctl.event(left) else { panic!("never happened: {what}") };
            match &e {
                Event::State(s) => self.state = s.clone(),
                Event::Connection(c) => self.connection = *c,
                _ => {}
            }
            if done(self, &e) {
                return;
            }
        }
    }

    fn connected(&mut self) {
        self.until("connected", |s, _| matches!(s.connection, Connection::Connected(_)));
    }
}

#[test]
fn the_controller_uses_the_connected_earbuds_unless_told_otherwise() {
    let sim = Simulator::new(&[sim::find("Clip1").unwrap(), sim::find("Air6").unwrap()]);
    let mut s = Session::start(&sim, None);
    let mut seen = None;
    s.until("connected", |s, e| {
        if let Event::Earbuds { list, current } = e {
            seen = Some((list.len(), list[*current].name.clone()));
        }
        matches!(s.connection, Connection::Connected(_))
    });
    assert_eq!(seen, Some((2, "SOUNDPEATS Clip1".into())));

    // Another pair, then again without saying which.
    let other = sim.earbuds().unwrap()[1].address;
    for address in [Some(other), None] {
        s.ctl.send(Command::Connect { address, link: LinkChoice::Auto });
        let mut model = String::new();
        s.until("connected again", |s, e| {
            if let Event::Model(m) = e {
                model = m.name.clone();
            }
            !model.is_empty() && matches!(e, Event::Connection(Connection::Connected(_))) && s.state.firmware.is_some()
        });
        assert_eq!(model, "Air6 Pro");
    }
}

#[test]
fn the_controller_reports_changes_made_on_the_earbuds() {
    let sim = Simulator::new(&[sim::find("H3").unwrap()]);
    let mut s = Session::start(&sim, None);
    s.connected();
    s.ctl.send(Command::Set(Setting::NoiseControl(NoiseControl::Anc)));
    s.until("noise cancelling", |s, _| s.state.noise_control == Some(NoiseControl::Anc));
    s.ctl.send(Command::Disconnect);
    s.until("disconnected", |s, _| s.connection == Connection::Disconnected);
}

#[test]
fn settings_in_line_do_not_jump_back() {
    let sim = Simulator::new(&[sim::find("POP Clip2").unwrap()]);
    let mut s = Session::start(&sim, None);
    s.connected();
    s.until("read", |_, e| matches!(e, Event::State(_)));
    let settings = [
        Setting::Switch(Switch::GameMode, true),
        Setting::Switch(Switch::MovieMode, true),
        Setting::Switch(Switch::Privacy, true),
        Setting::Level(Level::PromptVolume, 70),
    ];
    for setting in settings {
        s.ctl.send(Command::Set(setting));
    }
    let mut states = 0;
    s.until("all four", |s, e| {
        if matches!(e, Event::State(_)) {
            states += 1;
            assert!(settings.iter().all(|x| s.state.shows(x)), "state {states} shows an old value");
        }
        states == settings.len()
    });
}

#[test]
fn the_controller_connects_again_after_a_restart() {
    for name in ["Air6", "C30", "Capsule3"] {
        let sim = Simulator::new(&[sim::find(name).unwrap()]);
        let mut s = Session::start(&sim, None);
        s.until("read", |s, e| matches!(e, Event::State(_)) && s.state.switch(Switch::Ldac) == Some(false));
        s.ctl.send(Command::Set(Setting::Switch(Switch::Ldac, true)));
        s.until("the restart", |s, _| s.connection == Connection::Connecting);
        s.until("LDAC on", |s, _| s.state.switch(Switch::Ldac) == Some(true) && matches!(s.connection, Connection::Connected(_)));
        assert_eq!(s.state.switch(Switch::Multipoint), Some(false), "{name}");
    }
}

#[test]
fn fit_tests_end_by_themselves() {
    for (name, result) in [("Air6", (Fit::Good, Fit::Bad)), ("C30", (Fit::Good, Fit::Good))] {
        let sim = Simulator::new(&[sim::find(name).unwrap()]);
        let mut s = Session::start(&sim, None);
        s.until("read", |s, _| s.state.fit_test);
        assert_eq!(s.state.noise_control, Some(NoiseControl::Anc));
        s.ctl.send(Command::FitTest(true));
        s.until("testing", |s, _| s.state.fit_testing);
        // Noise control stays on during the test on the Air6 Pro only.
        let during = if name == "Air6" { NoiseControl::Anc } else { NoiseControl::Off };
        assert_eq!(s.state.noise_control, Some(during));
        s.until("the result", |s, _| !s.state.fit_testing && s.state.fit.is_some());
        assert_eq!(s.state.fit, Some(result), "{name}");
        assert_eq!(s.state.noise_control, Some(NoiseControl::Anc), "{name}");
    }
}

#[test]
fn no_earbuds_is_an_error_with_a_message() {
    let mut s = Session::start(&Simulator::new(&[]), None);
    let mut message = String::new();
    s.until("the error", |_, e| {
        if let Event::Error { message: m, .. } = e {
            message = m.clone();
        }
        matches!(e, Event::Connection(Connection::Disconnected))
    });
    assert!(message.contains("ペアリング"), "{message}");
}
