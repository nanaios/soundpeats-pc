//! The whole app driven headless, with simulated earbuds and a made-up mouse. Things are found
//! by the text they show.

use std::time::{Duration, Instant};

use eframe::egui::{Context, Event, Modifiers, OutputCommand, PointerButton, Pos2, RawInput, Rect, Shape, Vec2, pos2, vec2};
use peats::feature::{Level, NoiseControl, Switch};
use peats::proto::{self, cmd};
use peats::sim::{self, Simulator};

use super::pages::Page;
use crate::App;

struct Robot {
    ctx: Context,
    app: App,
    sim: Simulator,
    size: Vec2,
    start: Instant,
    /// What the last frame showed, in drawing order.
    texts: Vec<(String, Rect)>,
    copied: Option<String>,
}

fn collect(shape: &Shape, texts: &mut Vec<(String, Rect)>) {
    match shape {
        Shape::Text(t) => texts.push((t.galley.text().to_string(), t.galley.rect.translate(t.pos.to_vec2()))),
        Shape::Vec(shapes) => shapes.iter().for_each(|s| collect(s, texts)),
        _ => {}
    }
}

impl Robot {
    /// The app, connected to the first of these simulated earbuds.
    fn new(models: &[&str]) -> Robot {
        let models: Vec<_> = models.iter().map(|m| sim::find(m).expect("a simulated model")).collect();
        let sim = Simulator::new(&models);
        let ctx = Context::default();
        let app = App::with(&ctx, Box::new(sim.share()));
        let size = vec2(1040.0, 1600.0);
        let mut r = Robot { ctx, app, sim, size, start: Instant::now(), texts: Vec::new(), copied: None };
        r.until("connected", |r| r.app.connected());
        // The EQ and the fit test are found out a moment later.
        let wants_eq = r.app.model.as_ref().is_some_and(|m| m.is_qualcomm());
        r.until("everything read", |r| !wants_eq || r.app.state.fit_test);
        r
    }

    fn frame(&mut self, events: Vec<Event>) {
        let input = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, self.size)),
            time: Some(self.start.elapsed().as_secs_f64()),
            events,
            ..Default::default()
        };
        let mut output = self.ctx.run_ui(input, |ui| self.app.draw(ui));
        output.textures_delta.clear();
        self.texts.clear();
        for s in &output.shapes {
            collect(&s.shape, &mut self.texts);
        }
        for c in output.platform_output.commands {
            if let OutputCommand::CopyText(text) = c {
                self.copied = Some(text);
            }
        }
    }

    /// Draws frames until `done`; panics after ten seconds.
    fn until(&mut self, what: &str, done: impl Fn(&Robot) -> bool) {
        let start = Instant::now();
        loop {
            self.frame(vec![]);
            if done(self) {
                return;
            }
            assert!(start.elapsed() < Duration::from_secs(10), "never happened: {what}; {:?}", self.app.error);
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    fn open(&mut self, page: Page) {
        self.app.page = page;
        // Sizes settle in the second frame.
        self.frame(vec![]);
        self.frame(vec![]);
    }

    fn shows(&self, text: &str) -> bool {
        self.texts.iter().any(|t| t.0 == text)
    }

    /// Where a text is; the one on top if it is there more than once.
    fn find(&self, text: &str) -> Rect {
        let all = || self.texts.iter().map(|t| &t.0).collect::<Vec<_>>();
        self.texts.iter().rev().find(|t| t.0 == text).unwrap_or_else(|| panic!("no {text} in {:?}", all())).1
    }

    fn click_at(&mut self, pos: Pos2) {
        let button = |pressed| Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE };
        self.frame(vec![Event::PointerMoved(pos)]);
        self.frame(vec![button(true)]);
        self.frame(vec![button(false)]);
        self.frame(vec![]);
    }

    fn click(&mut self, text: &str) {
        self.click_at(self.find(text).center());
    }

    /// Clicks the switch in the row with this header.
    fn toggle(&mut self, header: &str) {
        let y = self.find(header).center().y;
        let label = self.texts.iter().filter(|t| t.0 == "オン" || t.0 == "オフ").map(|t| t.1.center());
        let nearest = label.min_by(|a, b| (a.y - y).abs().total_cmp(&(b.y - y).abs())).expect("a switch");
        assert!((nearest.y - y).abs() < 30.0, "no switch next to {header}");
        self.click_at(nearest);
    }

    fn sent(&self, id: u16, payload: &[u8]) -> bool {
        self.sim.received(0).iter().any(|c| c.0 == id && c.1 == payload)
    }
}

#[test]
fn every_page_draws_for_every_model() {
    for m in sim::MODELS {
        let mut r = Robot::new(&[m.name]);
        for width in [1040.0, 660.0] {
            r.size.x = width;
            for page in Page::MAIN.into_iter().chain([Page::About]) {
                r.open(page);
                let there = r.app.has_page(page);
                assert_eq!(r.app.page, if there { page } else { Page::Home }, "{}", m.name);
                // egui writes "First use of ID …" over widgets that share an id.
                let clash = r.texts.iter().find(|t| t.0.contains(" use of "));
                assert!(clash.is_none(), "{} {page:?}: {clash:?}", m.name);
            }
        }
    }
}

#[test]
fn pages_follow_the_model() {
    let shown = |model| {
        let r = Robot::new(&[model]);
        Page::MAIN.into_iter().filter(|&p| r.app.has_page(p)).collect::<Vec<_>>()
    };
    assert_eq!(shown("Air6 Pro"), Page::MAIN);
    assert_eq!(shown("T3 Pro"), [Page::Home, Page::Sound, Page::Touch, Page::Connection, Page::General]);
    assert_eq!(shown("Capsule3"), [Page::Home, Page::Sound, Page::Touch, Page::Connection]);
}

#[test]
fn home_page() {
    let mut r = Robot::new(&["Air6 Pro"]);
    r.open(Page::Home);
    r.toggle("ゲームモード");
    assert_eq!(r.app.state.switch(Switch::GameMode), Some(true), "shown at once");
    r.until("game mode", |r| r.sent(cmd::SET_GAME_MODE, &[1]));
    r.click("外音取り込み");
    r.until("transparency", |r| r.sent(cmd::SET_NOISE_CANCELLATION_MODE, &[2]));
    r.click("音声強調");
    r.until("the scene", |r| r.sent(cmd::SET_TRANSPARENCY_SCENE_MODE, &[1]));
    assert_eq!(r.app.state.noise_control, Some(NoiseControl::Transparency));

    // No noise control, no card for it.
    let mut r = Robot::new(&["Clip1"]);
    r.open(Page::Home);
    assert!(!r.shows("ノイズコントロール") && r.shows("ゲームモード"));
}

#[test]
fn drop_downs_and_sliders() {
    let mut r = Robot::new(&["Air6 Pro"]);
    r.open(Page::General);
    let header = r.find("自動電源オフ").center();
    r.click_at(pos2(r.size.x - 120.0, header.y));
    r.click("30 分");
    r.until("power-off", |r| r.sent(cmd::SET_AUTO_SHUTDOWN_TIME, &[30]));

    // The slider is to the left of its value.
    let value = r.find("35 %").center();
    r.click_at(pos2(value.x - 146.0, value.y));
    let set = |r: &Robot| r.sim.received(0).iter().find(|c| c.0 == cmd::SET_PROMPT_VOLUME).map(|c| c.1[0]);
    r.until("prompt volume", |r| set(r).is_some());
    let volume = set(&r).unwrap();
    assert!((45..=55).contains(&volume), "{volume}");
    assert_eq!(r.app.state.level(Level::PromptVolume), Some(volume));

    // An effect with a mode.
    let mut r = Robot::new(&["POP Clip2"]);
    r.open(Page::Sound);
    r.click("ムービー");
    r.click("音楽");
    r.until("the mode", |r| r.sent(cmd::SET_SPACE_MODEL, &[1]));
}

#[test]
fn touch_actions() {
    let mut r = Robot::new(&["Air6 Pro"]);
    r.open(Page::Touch);
    r.click("ノイズコントロール切り替え");
    r.click("前の曲");
    r.until("the action", |r| r.sent(cmd::SET_CUSTOM_OPERATION_MAPPING, &[7, 5]));
    // Without noise control there is nothing to switch.
    let mut r = Robot::new(&["Clip1"]);
    r.open(Page::Touch);
    r.click("前の曲");
    assert!(r.shows("音声アシスタント") && !r.shows("ノイズコントロール切り替え"));
}

#[test]
fn restarts_ask_first() {
    let mut r = Robot::new(&["Air6 Pro"]);
    r.open(Page::Connection);
    r.click("LDAC");
    assert!(r.shows("使えなくなる機能：ゲームモード"));
    r.click("キャンセル");
    r.frame(vec![]);
    assert!(r.app.confirm.is_none());
    r.click("LDAC");
    r.click("切り替える");
    r.until("the restart", |r| !r.app.connected());
    assert!(!r.app.state.key_mapping.is_empty(), "what was known stays while the earbuds restart");
    r.until("LDAC", |r| r.app.connected() && r.app.state.switch(Switch::Ldac) == Some(true));
    assert_eq!(r.app.notice, None);
    let sent = r.sim.received(0).iter().filter(|c| c.0 == cmd::SET_LDAC).count();
    assert_eq!(sent, 1);

    // Two switches where the two are not one choice.
    let mut r = Robot::new(&["C30"]);
    r.open(Page::Connection);
    r.toggle("LDAC");
    assert!(r.shows("使えなくなる機能：ゲームモード、ムービーモード"));
    r.click("オンにする");
    r.until("LDAC", |r| r.app.connected() && r.app.state.switch(Switch::Ldac) == Some(true));
    r.open(Page::Sound);
    r.toggle("ゲームモード");
    assert_eq!(r.app.state.switch(Switch::GameMode), Some(false), "not while LDAC is on");
}

#[test]
fn tools() {
    let mut r = Robot::new(&["C30"]);
    r.open(Page::Tools);
    r.click("左を鳴らす");
    r.click("鳴らす");
    r.until("ringing", |r| r.sent(cmd::SET_LEFT_EAR_RING, &[1]));
    r.click("左を止める");
    r.until("quiet", |r| r.sent(cmd::SET_LEFT_EAR_RING, &[0]));
    // The fit test and the drainage both have this button; the drainage is the last one.
    r.click("始める");
    assert!(r.shows("排水を始めますか？"));
    r.click("始める");
    r.until("drainage", |r| r.sent(cmd::SET_WATER_DRAINAGE, &[1]));
}

#[test]
fn another_pair_of_earbuds() {
    let mut r = Robot::new(&["Clip1", "T3 Pro"]);
    assert_eq!(r.app.name(), "Clip1");
    r.open(Page::Connection);
    r.click("Clip1");
    r.click("T3 Pro");
    let code = r.app.state.firmware.as_ref().map(|f| f.code.as_str());
    assert!(matches!(code, None | Some("ZKLXT3PRO")), "{code:?} is from the other pair");
    r.until("the other pair", |r| r.app.connected());
    assert_eq!(r.app.name(), "T3 Pro");
    assert_eq!(r.app.state.firmware.as_ref().unwrap().code, "ZKLXT3PRO");
}

#[test]
fn the_report_is_copied() {
    let mut r = Robot::new(&["Air6 Pro"]);
    r.open(Page::About);
    r.click("コピー");
    r.until("the report", |r| r.copied.is_some());
    let text = r.copied.as_ref().unwrap();
    assert!(text.contains("S27_") && text.contains(proto::command_name(cmd::GET_VOLUME_BALANCE).unwrap()), "{text}");
    r.frame(vec![]);
    assert!(r.shows("コピーしました"));
}
