//! In-app update controller and dialog (wraps the `nexus-update` crate).
//!
//! All network and install work runs on short-lived worker threads. The UI
//! thread only drains a channel, draws a modal and sets a quit flag.

use std::path::PathBuf;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::{SystemTime, UNIX_EPOCH};

#[cfg(unix)]
use nexus_update::apply::HandOffPlan;
use nexus_update::apply::{HelperArgs, parse_helper_args};
use nexus_update::install::{InstallKind, current_asset_key, detect_current};
use nexus_update::state::{UpdateState, should_auto_check};
use nexus_update::version::{Decision, decide};
use nexus_update::{CURRENT_VERSION, Feed, UpdateError};

pub const RELEASES_URL: &str =
    "https://github.com/joshuadsutcliff/nexus-system-monitor/releases/latest";
const APP: &str = "Nexus System Monitor";

/// What the process does before any window, logging or single-instance work.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EarlyAction {
    Version,
    Help,
    Helper(HelperArgs),
    HelperMalformed,
    Continue,
}

/// Pure classification of the command line (without argv[0]).
pub fn early_action(args: &[String]) -> EarlyAction {
    if args.iter().any(|a| a == "--update-helper") {
        return match parse_helper_args(args) {
            Some(h) => EarlyAction::Helper(h),
            None => EarlyAction::HelperMalformed,
        };
    }
    const VALUE_FLAGS: [&str; 8] = [
        "--screenshot-out",
        "--auto-exit-ms",
        "--disk-mode",
        "--view",
        "--page",
        "--preset",
        "--theme",
        "--window-size",
    ];
    let mut it = args.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--version" | "-V" => return EarlyAction::Version,
            "--help" | "-h" => return EarlyAction::Help,
            f if VALUE_FLAGS.contains(&f) => {
                it.next();
            }
            _ => {}
        }
    }
    EarlyAction::Continue
}

pub fn usage_text() -> String {
    format!(
        "{APP} {CURRENT_VERSION}\n\nUsage: nexus-monitor [OPTIONS]\n\n\
Options:\n  \
--screenshot-out <PATH>   Save a screenshot to PATH and exit\n  \
--screenshot-redact       Mask IP, hostname, and local paths in screenshots\n  \
--auto-exit-ms <MS>       Exit after MS milliseconds\n  \
--disk-mode <1-3>         Initial disk view mode\n  \
--no-single-instance      Do not use the single-instance guard\n  \
--view <NAME>             Open a specific view\n  \
--window-size <WxH>      Initial window size, for example 1280x820\n  \
-V, --version             Print the version and exit\n  \
-h, --help                Print this help and exit\n"
    )
}

/// Handle early arguments. Returns `Some(exit_code)` when the process must
/// exit now, `None` to continue into the GUI.
pub fn handle_early_args(args: &[String]) -> Option<i32> {
    match early_action(args) {
        EarlyAction::Continue => None,
        EarlyAction::Version => {
            println!("nexus-monitor {CURRENT_VERSION}");
            Some(0)
        }
        EarlyAction::Help => {
            print!("{}", usage_text());
            Some(0)
        }
        EarlyAction::HelperMalformed => {
            eprintln!("nexus-monitor: malformed --update-helper arguments");
            Some(2)
        }
        EarlyAction::Helper(h) => Some(run_helper_mode(&h)),
    }
}

#[cfg(windows)]
fn run_helper_mode(h: &HelperArgs) -> i32 {
    nexus_update::apply::run_helper_logged(h)
}

#[cfg(not(windows))]
fn run_helper_mode(_h: &HelperArgs) -> i32 {
    eprintln!("nexus-monitor: --update-helper is only supported on Windows");
    2
}

#[derive(Debug, Clone)]
pub enum Phase {
    Idle,
    Checking,
    UpToDate,
    Available { feed: Feed },
    Downloading,
    ReadyToInstall,
    Error(String),
    NoticeOnly { feed: Feed },
}

enum Msg {
    Checked {
        manual: bool,
        result: Result<Feed, UpdateError>,
    },
    HandOff(Feed, Result<(), String>),
}

pub struct UpdateController {
    ctx: egui::Context,
    state: UpdateState,
    state_path: PathBuf,
    pub phase: Phase,
    dialog_open: bool,
    install_error: Option<String>,
    tx: Sender<Msg>,
    rx: Receiver<Msg>,
    quit: bool,
}

fn now_unix() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

impl UpdateController {
    pub fn new(ctx: egui::Context) -> Self {
        let state_path = crate::prefs::app_support_dir().join("update-state.json");
        let (tx, rx) = channel();
        Self {
            ctx,
            state: UpdateState::load(&state_path),
            state_path,
            phase: Phase::Idle,
            dialog_open: false,
            install_error: None,
            tx,
            rx,
            quit: false,
        }
    }

    fn save_state(&self) {
        if let Err(e) = self.state.save(&self.state_path) {
            eprintln!("update: could not save state: {e}");
        }
    }

    /// Start the throttled launch check, if due.
    pub fn start_auto_check(&mut self) {
        if should_auto_check(&self.state, now_unix()) {
            self.start_check(false);
        }
    }

    /// User-requested check: always runs and always shows a result.
    pub fn request_manual_check(&mut self) {
        if matches!(self.phase, Phase::Checking | Phase::Downloading) {
            self.dialog_open = true;
            return;
        }
        self.start_check(true);
    }

    fn start_check(&mut self, manual: bool) {
        if matches!(self.phase, Phase::Checking | Phase::Downloading) {
            return;
        }
        self.phase = Phase::Checking;
        self.install_error = None;
        if manual {
            self.dialog_open = true;
        }
        let tx = self.tx.clone();
        let ctx = self.ctx.clone();
        std::thread::spawn(move || {
            let result =
                nexus_update::source::feed_url().and_then(|u| nexus_update::source::fetch_feed(&u));
            let _ = tx.send(Msg::Checked { manual, result });
            ctx.request_repaint();
        });
    }

    /// True once after a successful hand-off: the caller must quit normally.
    pub fn take_quit(&mut self) -> bool {
        std::mem::take(&mut self.quit)
    }

    fn poll(&mut self) {
        while let Ok(msg) = self.rx.try_recv() {
            match msg {
                Msg::Checked { manual, result } => self.on_checked(manual, result),
                Msg::HandOff(_, Ok(())) => {
                    self.phase = Phase::ReadyToInstall;
                    self.quit = true;
                }
                Msg::HandOff(feed, Err(reason)) => self.on_install_failed(feed, reason),
            }
        }
    }

    fn on_install_failed(&mut self, feed: Feed, reason: String) {
        eprintln!("update: install failed: {reason}");
        self.install_error = Some(reason);
        self.dialog_open = true;
        self.phase = Phase::Available { feed };
    }

    fn on_checked(&mut self, manual: bool, result: Result<Feed, UpdateError>) {
        self.state.last_check_unix = Some(now_unix());
        self.save_state();
        match result {
            Err(e) => {
                eprintln!("update: check failed: {e}");
                self.phase = Phase::Error(e.to_string());
                self.dialog_open = manual;
            }
            Ok(feed) => {
                let decision = decide(
                    CURRENT_VERSION,
                    &feed,
                    self.state.skipped_version.as_deref(),
                    manual,
                );
                match decision {
                    Decision::Available { .. } => {
                        let kind = detect_current();
                        let can_install =
                            !matches!(kind, InstallKind::LinuxManaged | InstallKind::Unknown)
                                && current_asset_key(&kind)
                                    .is_some_and(|k| feed.assets.contains_key(k));
                        self.phase = if can_install {
                            Phase::Available { feed }
                        } else {
                            Phase::NoticeOnly { feed }
                        };
                        self.dialog_open = true;
                    }
                    Decision::UpToDate => {
                        self.phase = Phase::UpToDate;
                        self.dialog_open = manual;
                    }
                    Decision::RejectedDowngrade { feed_version } => {
                        eprintln!("update: feed version {feed_version} is older; ignoring");
                        self.phase = Phase::UpToDate;
                        self.dialog_open = manual;
                    }
                    Decision::Skipped { version } => {
                        eprintln!("update: {version} is skipped");
                        self.phase = Phase::Idle;
                        self.dialog_open = false;
                    }
                }
            }
        }
    }

    fn start_install(&mut self, feed: Feed) {
        self.phase = Phase::Downloading;
        self.install_error = None;
        let tx = self.tx.clone();
        let ctx = self.ctx.clone();
        std::thread::spawn(move || {
            let r = install_blocking(&feed).map_err(|e| e.to_string());
            let _ = tx.send(Msg::HandOff(feed, r));
            ctx.request_repaint();
        });
    }

    /// Draw the dialog. Call once per frame from the main window.
    pub fn show(&mut self, ctx: &egui::Context) {
        self.poll();
        if !self.dialog_open {
            return;
        }
        let phase = self.phase.clone();
        let mut action = DialogAction::None;
        let style = ctx.global_style();
        let opaque = style.visuals.window_fill().to_opaque();
        let frame = egui::Frame::window(&style).fill(opaque);
        egui::Modal::new(egui::Id::unique("nexus_update_modal"))
            .frame(frame)
            .show(ctx, |ui| {
                ui.set_width(420.0);
                action = draw_dialog(ui, &phase, self.install_error.as_deref());
            });
        match action {
            DialogAction::None => {}
            DialogAction::Close => self.dialog_open = false,
            DialogAction::Skip(v) => {
                self.state.skipped_version = Some(v);
                self.save_state();
                self.dialog_open = false;
            }
            DialogAction::Install(feed) => self.start_install(feed),
            DialogAction::OpenReleases => open_url(RELEASES_URL),
        }
    }

    /// Settings controls: auto-check checkbox and manual check button.
    pub fn settings_controls(&mut self, ui: &mut egui::Ui) {
        let mut auto = self.state.auto_check;
        ui.horizontal(|ui| {
            ui.set_min_width(ui.available_width());
            ui.label("Check for updates on launch");
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.checkbox(&mut auto, "").changed() {
                    self.state.auto_check = auto;
                    self.save_state();
                }
            });
        });
        ui.add_space(4.0);
        let busy = matches!(self.phase, Phase::Checking | Phase::Downloading);
        ui.horizontal(|ui| {
            ui.set_min_width(ui.available_width());
            ui.label(format!("Current version: v{CURRENT_VERSION}"));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui
                    .add_enabled(!busy, egui::Button::new("Check for Updates..."))
                    .clicked()
                {
                    self.request_manual_check();
                }
            });
        });
    }
}

enum DialogAction {
    None,
    Close,
    Skip(String),
    Install(Feed),
    OpenReleases,
}

fn draw_dialog(ui: &mut egui::Ui, phase: &Phase, install_error: Option<&str>) -> DialogAction {
    let mut action = DialogAction::None;
    match phase {
        Phase::Checking => {
            ui.heading("Checking for updates");
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label("Checking for updates...");
            });
        }
        Phase::Downloading | Phase::ReadyToInstall => {
            ui.heading("Updating");
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label("Downloading update...");
            });
        }
        Phase::UpToDate | Phase::Idle => {
            ui.heading("No update available");
            ui.label(format!("{APP} {CURRENT_VERSION} is the latest version."));
            if ui.button("OK").clicked() {
                action = DialogAction::Close;
            }
        }
        Phase::Error(reason) => {
            ui.heading("Update check failed");
            ui.label(format!("{APP} could not check for updates. {reason}"));
            if ui.button("OK").clicked() {
                action = DialogAction::Close;
            }
        }
        Phase::Available { feed } => {
            ui.heading("Update available");
            ui.label(format!(
                "{APP} {} is available. You have {CURRENT_VERSION}.",
                feed.version
            ));
            notes(ui, &feed.notes);
            if let Some(err) = install_error {
                ui.colored_label(
                    ui.visuals().error_fg_color,
                    format!(
                        "The update did not install. {APP} {CURRENT_VERSION} still works. {err}"
                    ),
                );
            }
            ui.horizontal(|ui| {
                if ui.button("Install and Restart").clicked() {
                    action = DialogAction::Install(feed.clone());
                }
                if ui.button("Later").clicked() {
                    action = DialogAction::Close;
                }
                if ui.button("Skip This Version").clicked() {
                    action = DialogAction::Skip(feed.version.clone());
                }
            });
        }
        Phase::NoticeOnly { feed } => {
            ui.heading("Update available");
            ui.label(format!(
                "{APP} {} is available. Install it with the same method you used to install {APP}.",
                feed.version
            ));
            notes(ui, &feed.notes);
            ui.horizontal(|ui| {
                if ui.button("Open Releases Page").clicked() {
                    action = DialogAction::OpenReleases;
                }
                if ui.button("Later").clicked() {
                    action = DialogAction::Close;
                }
                if ui.button("Skip This Version").clicked() {
                    action = DialogAction::Skip(feed.version.clone());
                }
            });
        }
    }
    action
}

fn notes(ui: &mut egui::Ui, text: &str) {
    ui.add_space(6.0);
    egui::ScrollArea::vertical()
        .id_salt("update_notes")
        .max_height(200.0)
        .show(ui, |ui| {
            ui.label(text);
        });
    ui.add_space(6.0);
}

/// Download the platform asset, then start the platform hand-off.
fn install_blocking(feed: &Feed) -> Result<(), UpdateError> {
    let kind = detect_current();
    let key = current_asset_key(&kind).ok_or(UpdateError::NoAsset)?;
    let asset = feed.assets.get(key).ok_or(UpdateError::NoAsset)?;
    // Exclusive create, random name, mode 0700: nobody else can pre-create or
    // swap the payload between verification and the hand-off.
    let dir =
        nexus_update::apply::create_private_dir(&std::env::temp_dir(), "nexus-update-dl-", false)?;
    let name = asset
        .url
        .rsplit('/')
        .next()
        .filter(|s| !s.is_empty())
        .unwrap_or("nexus-update.bin");
    let payload = dir.join(name);
    nexus_update::source::download_asset(asset, &payload)?;
    hand_off(&kind, payload, &asset.minisig)
}

#[cfg(windows)]
fn hand_off(kind: &InstallKind, payload: PathBuf, minisig: &str) -> Result<(), UpdateError> {
    let sig_path = payload.with_extension("minisig");
    std::fs::write(&sig_path, minisig)?;
    nexus_update::apply::spawn_windows_helper(&payload, &sig_path, kind)
}

#[cfg(unix)]
fn hand_off(kind: &InstallKind, payload: PathBuf, _minisig: &str) -> Result<(), UpdateError> {
    let plan = HandOffPlan::for_current(kind.clone(), payload)?;
    let script = nexus_update::apply::write_unix_handoff_script(&plan)?;
    nexus_update::apply::spawn_unix_handoff(&script)
}

pub fn open_url(url: &str) {
    #[cfg(target_os = "macos")]
    let _ = std::process::Command::new("/usr/bin/open").arg(url).spawn();
    #[cfg(target_os = "windows")]
    let _ = std::process::Command::new("cmd")
        .args(["/C", "start", "", url])
        .spawn();
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    let _ = std::process::Command::new("xdg-open").arg(url).spawn();
}

#[cfg(test)]
mod tests {
    use super::*;

    fn v(a: &[&str]) -> Vec<String> {
        a.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn classifies_early_args() {
        assert_eq!(early_action(&v(&[])), EarlyAction::Continue);
        assert_eq!(early_action(&v(&["--view", "cpu"])), EarlyAction::Continue);
        assert_eq!(early_action(&v(&["--version"])), EarlyAction::Version);
        assert_eq!(early_action(&v(&["-V"])), EarlyAction::Version);
        assert_eq!(early_action(&v(&["--help"])), EarlyAction::Help);
        assert_eq!(early_action(&v(&["-h"])), EarlyAction::Help);
        assert_eq!(
            early_action(&v(&["--screenshot-out", "-h"])),
            EarlyAction::Continue
        );
        assert_eq!(
            early_action(&v(&["--view", "--version"])),
            EarlyAction::Continue
        );
        assert_eq!(
            early_action(&v(&["--disk-mode", "2", "-V"])),
            EarlyAction::Version
        );
        assert_eq!(
            early_action(&v(&["--update-helper"])),
            EarlyAction::HelperMalformed
        );
        let h = early_action(&v(&[
            "--update-helper",
            "--wait-pid",
            "7",
            "--installer",
            "a.exe",
            "--minisig",
            "a.sig",
            "--relaunch",
            "n.exe",
            "--version",
        ]));
        assert!(matches!(h, EarlyAction::Helper(ref a) if a.wait_pid == 7));
    }

    #[test]
    fn failed_install_keeps_available_with_error() {
        let ctx = egui::Context::default();
        let mut c = UpdateController::new(ctx);
        let feed = Feed {
            version: "9.9.9".into(),
            pub_date: String::new(),
            notes: String::new(),
            assets: Default::default(),
        };
        c.on_install_failed(feed, "boom".into());
        assert!(matches!(c.phase, Phase::Available { .. }));
        assert_eq!(c.install_error.as_deref(), Some("boom"));
    }

    #[test]
    fn usage_lists_flags() {
        let u = usage_text();
        for f in [
            "--screenshot-out",
            "--screenshot-redact",
            "--auto-exit-ms",
            "--disk-mode",
            "--no-single-instance",
            "--view",
            "--window-size",
            "--version",
            "--help",
        ] {
            assert!(u.contains(f), "{f}");
        }
    }
}
