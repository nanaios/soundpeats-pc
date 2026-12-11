//! Updates in the GUI: a check at start-up (release builds), a bar when a newer release
//! exists, and a card on the About page to check by hand. Network work runs on a thread of
//! its own; [`Updater::poll`] picks up the result.

use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver};
use std::thread;

use eframe::egui::{self, Ui};
use peats::update::{self, Release, Version};

use super::icons;
use super::widgets::{self, Kind, Severity, setting_card};
use crate::App;

pub enum Status {
    /// Not checked, or a check at start-up failed (that is not worth a message).
    Idle,
    Checking,
    UpToDate,
    Available(Release),
    Downloading(Release),
    /// The installer is running; the app is closing.
    Installing,
    Failed(String),
}

enum Done {
    Checked(Result<Option<Release>, String>),
    Downloaded(Result<PathBuf, String>),
}

pub struct Updater {
    pub status: Status,
    /// The user started the last check: report "up to date" and errors too.
    manual: bool,
    /// The bar about a new release was closed.
    dismissed: bool,
    rx: Option<Receiver<Done>>,
}

impl Updater {
    pub fn new() -> Self {
        Updater { status: Status::Idle, manual: false, dismissed: false, rx: None }
    }

    fn busy(&self) -> bool {
        matches!(self.status, Status::Checking | Status::Downloading(_) | Status::Installing)
    }

    pub fn check(&mut self, ctx: &egui::Context, manual: bool) {
        if self.busy() {
            return;
        }
        self.manual = manual;
        self.status = Status::Checking;
        self.run(ctx, || Done::Checked(update::check().map_err(|e| e.to_string())));
    }

    fn install(&mut self, ctx: &egui::Context) {
        let Status::Available(release) = &self.status else { return };
        let release = release.clone();
        self.status = Status::Downloading(release.clone());
        self.run(ctx, move || Done::Downloaded(update::download(&release).map_err(|e| e.to_string())));
    }

    fn run(&mut self, ctx: &egui::Context, work: impl FnOnce() -> Done + Send + 'static) {
        let (tx, rx) = mpsc::channel();
        let ctx = ctx.clone();
        thread::Builder::new()
            .name("update".into())
            .spawn(move || {
                let _ = tx.send(work());
                ctx.request_repaint();
            })
            .expect("spawn update thread");
        self.rx = Some(rx);
    }

    /// Takes in a finished check or download. True once the installer was started: the app
    /// should close so its exe can be replaced.
    pub fn poll(&mut self) -> bool {
        let Some(done) = self.rx.as_ref().and_then(|rx| rx.try_recv().ok()) else { return false };
        self.rx = None;
        match done {
            Done::Checked(Ok(Some(release))) => {
                self.status = Status::Available(release);
                self.dismissed = false;
            }
            Done::Checked(Ok(None)) => self.status = Status::UpToDate,
            Done::Checked(Err(e)) if self.manual => self.status = Status::Failed(format!("更新を確認できませんでした: {e}")),
            Done::Checked(Err(_)) => self.status = Status::Idle,
            Done::Downloaded(Ok(path)) => match update::launch_installer(&path) {
                Ok(()) => {
                    self.status = Status::Installing;
                    return true;
                }
                Err(e) => self.status = Status::Failed(format!("インストーラーを起動できませんでした: {e}")),
            },
            Done::Downloaded(Err(e)) => self.status = Status::Failed(format!("更新をダウンロードできませんでした: {e}")),
        }
        false
    }

    /// Made-up state for `SOUNDPEATS_DEMO=update`.
    pub fn demo(&mut self) {
        self.status = Status::Available(Release {
            version: Version(9, 9, 9),
            page_url: "https://github.com/nanaios/soundpeats-pc/releases".into(),
            installer_name: String::new(),
            installer_url: String::new(),
            checksum_url: String::new(),
        });
    }
}

/// Opens a release page in the default browser (only GitHub pages: the address comes from
/// the network).
fn open_release_page(url: &str) {
    if url.starts_with("https://github.com/") {
        let _ = std::process::Command::new("explorer.exe").arg(url).spawn();
    }
}

impl App {
    /// The bar above every page: a new release, the download, or what went wrong.
    pub(crate) fn update_bar(&mut self, ui: &mut Ui) -> bool {
        let current = Version::current();
        let u = &mut self.updater;
        match &u.status {
            Status::Available(r) if !u.dismissed => {
                let (mut install, mut details) = (false, false);
                let text = format!("新しいバージョン {} があります（今は {current}）。", r.version);
                let closed = widgets::info_bar(ui, Severity::Info, false, "更新", &text, true, |ui| {
                    details = widgets::button(ui, Kind::Standard, None, "詳細").clicked();
                    install = widgets::button(ui, Kind::Accent, None, "更新する").clicked();
                });
                if details {
                    open_release_page(&r.page_url);
                }
                if install {
                    u.install(ui.ctx());
                } else if closed {
                    u.dismissed = true;
                }
            }
            Status::Downloading(r) => {
                let text = format!("バージョン {} をダウンロードしています…", r.version);
                widgets::info_bar(ui, Severity::Info, true, "", &text, false, |_| {});
            }
            Status::Installing => {
                widgets::info_bar(ui, Severity::Info, true, "", "インストーラーを起動しました。アプリを閉じます…", false, |_| {});
            }
            Status::Failed(e) => {
                if widgets::info_bar(ui, Severity::Error, false, "更新", e, true, |_| {}) {
                    u.status = Status::Idle;
                }
            }
            _ => return false,
        }
        true
    }

    /// The About page's card: state of the last check and a button to check now.
    pub(crate) fn update_card(&mut self, ui: &mut Ui) {
        let u = &mut self.updater;
        let description = match &u.status {
            Status::Idle | Status::Failed(_) => "GitHub の公開リポジトリに新しいバージョンがないか確認します。".to_string(),
            Status::Checking => "確認しています…".to_string(),
            Status::UpToDate => "最新のバージョンです。".to_string(),
            Status::Available(r) => format!("新しいバージョン {} があります。", r.version),
            Status::Downloading(r) => format!("バージョン {} をダウンロードしています…", r.version),
            Status::Installing => "インストーラーを起動しました。".to_string(),
        };
        let (mut check, mut install) = (false, false);
        let busy = u.busy();
        let available = matches!(u.status, Status::Available(_));
        setting_card(ui, icons::UPDATE, "更新", Some(&description), |ui| {
            if available {
                install = widgets::button(ui, Kind::Accent, None, "更新する").clicked();
            } else {
                ui.add_enabled_ui(!busy, |ui| {
                    check = widgets::button(ui, Kind::Standard, None, "更新を確認").clicked();
                });
            }
        });
        if check {
            u.check(ui.ctx(), true);
        }
        if install {
            u.install(ui.ctx());
        }
    }
}
