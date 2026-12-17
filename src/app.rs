//! The window of HeMiMizer: the first page (back up, set up, the tools), the wizard, the backup, the start dialog of
//! the setup (license terms, AMD installers, the password for the network drives – nothing runs before Run is
//! clicked), then the step it is on, out of how many, what it is doing and what failed; at the end what is left to do
//! by hand and a restart.

use crate::i18n::tr;
use crate::steps::{self, Event, Step};
use crate::theme::{self, Color32, Palette, glyph};
use crate::ui::{self, Btn, Tone, card, info_bar, row, section, text, two_lines};
use crate::{config, downloads, drivers, programs, sys};
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::{Duration, Instant};

#[path = "dl_page.rs"]
mod dl_page;
#[path = "iso_page.rs"]
mod iso_page;
#[path = "usb_page.rs"]
mod usb_page;

const REPO: &str = "https://github.com/Hemal1k/HeMiMizer";
const RESTART_DELAY: u64 = 20;

/// Something in the background changed (the steps, the backup, a download, the own update): the window looks again at
/// once instead of at its next quiet look.
pub static DIRTY: AtomicBool = AtomicBool::new(false);

/// For the threads: wakes the window.
pub fn wake() {
    DIRTY.store(true, Ordering::Relaxed);
}

actions!(hemimizer, [Escape, Confirm, ListUp, ListDown]);

/// The keys of the window: Esc closes a menu, a list or Settings; Enter and the arrows in an open list.
pub fn bind_keys(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("escape", Escape, None),
        KeyBinding::new("enter", Confirm, Some("HeMiMizerList")),
        KeyBinding::new("up", ListUp, Some("HeMiMizerList")),
        KeyBinding::new("down", ListDown, Some("HeMiMizerList")),
    ]);
}

/// How HeMiMizer was started.
#[derive(Clone, Copy, PartialEq)]
pub enum Mode {
    /// The first page, the wizard and the setup.
    Normal,
    /// `--resume`: the steps left before the restart, at once.
    Resume,
}

/// The pages of the wizard, in order.
#[derive(Clone, Copy, PartialEq)]
enum Page {
    Hardware,
    Browser,
    Apps,
    Windows,
    Settings,
    Folders,
    Save,
}

#[derive(Clone, Copy, PartialEq)]
enum Phase {
    /// "Make a Windows USB stick".
    Usb,
    /// "Make a custom Windows ISO".
    Iso,
    /// "Download Windows".
    Download,
    /// A backup protected with a password: the password first.
    Unlock,
    /// The first page: back up this PC (before a reinstall) or set it up (after one).
    Choose,
    /// The wizard: what the new PC gets (before the backup, or on the new PC without a backup).
    Wizard(Page),
    /// The backup runs, then its result.
    BackingUp,
    BackedUp,
    /// The start dialog of the setup (license terms, AMD installers, the password for the network drives, Run / Close).
    Start,
    Running,
    Finished,
}

#[derive(Clone, PartialEq)]
enum Dialog {
    Reboot,
}

#[derive(Clone)]
enum Action {
    Go(Phase),
    /// the wizard from the first page: true = before a backup, false = on the new PC
    StartWizard(bool),
    /// the next / previous page of the wizard
    Next,
    Prev,
    /// a program of the wizard on or off
    Pick(&'static str, bool),
    /// the browser: one or none
    Browser(Option<&'static str>),
    Offline(bool),
    /// the license terms accepted or not (at the setup)
    Accept(bool),
    /// the programs with license terms left out (at the setup)
    DropLicensed,
    /// a page of the wizard already visited (the steps on top)
    GoPage(Page),
    /// a section folded or unfolded (by its title)
    Fold(String),
    /// a starting point of the page Windows: 0 = recommended, 1 = like this PC, 2 = nothing
    Preset(u8),
    /// a step of Windows on or off
    WinOpt(&'static str, bool),
    AddFolder,
    RemoveFolder(usize),
    BrowseSaveTo,
    ToggleBackup(usize),
    /// The theme changed.
    SetTheme(u8),
    /// The end: HeMiMizer removes itself and its data, then closes.
    Done,
    RunBackup,
    OpenFolder,
    Pack,
    Unlock,
    Retry,
    UsbOpen,
    UsbRefresh,
    UsbBrowse,
    UsbMake,
    UsbAsk,
    UsbCancel,
    DlOpen,
    DlBrowse,
    DlStart,
    DlStop,
    DlToUsb(String),
    DlToIso(String),
    IsoOpen,
    IsoBrowse,
    IsoDrivers,
    IsoInstallers,
    IsoMake,
    IsoCancel,
    Start,
    Quit,
    AskReboot,
    About(bool),
    /// the own updates on / off (Settings → Updates)
    SetUpdates(bool),
    /// how often the own updates are looked for, in hours (0 = only at the start)
    SetUpdateHours(u8),
    /// the newer version downloaded and started in place of this one
    SelfUpdate,
    Open(String),
    OpenLicences,
    OpenLog,
    /// Settings → Logging on / off
    SetLogging(bool),
    OpenSettingsFolder,
    DefaultApps(&'static str),
    RestartNow,
    CancelRestart,
    /// browse for the installer of a driver: 0 = chipset, 1 = graphics
    BrowseDriver(usize),
    /// browse for a file that failed to download (index in need_files)
    BrowseFile(usize),
    /// choose the OC profile exported in Adrenalin (index of the backup item)
    PickOc(usize),
    RetryDownloads,
    ContinueDownloads,
    /// a combo box opened or closed (its id); None closes the open one
    Dropdown(Option<&'static str>),
    /// a box of the shortcuts of a program: 0 desktop, 1 Start, 2 taskbar, 3 with Windows
    Shortcut(u8, &'static str, bool),
    /// the dialog answered (Restart: true)
    DialogChoice(bool),
    /// Download Windows: the product and the processor, the language
    DlChoose(crate::msiso::Product, crate::msiso::Arch),
    DlLang(String),
    /// a change of the state of a page (a box ticked on the pages of the tools)
    Edit(Rc<dyn Fn(&mut HeMiMizerApp)>),
}

/// A job in the background: None = not asked, Some(None) = running, Some(Some(result)) = done.
type Job<T> = std::sync::Arc<std::sync::Mutex<Option<Option<Result<T, String>>>>>;

/// What a choice in a combo box does (by the index chosen).
type OnChoose = Rc<dyn Fn(usize) -> Action>;

pub struct HeMiMizerApp {
    /// the page scrolls back to its top on the next frame (the state of the ISO being made is there)
    scroll_top: bool,
    steps: Vec<Step>,
    /// The indices of the steps of this run, in order.
    chosen: Vec<usize>,
    phase: Phase,
    /// How many of `chosen` are finished.
    done: usize,
    current: Option<usize>,
    log_line: String,
    failures: Vec<(String, String)>,
    /// the steps that failed (indices), for "Try again"
    failed_steps: Vec<usize>,
    /// the overview of the start page: the steps that will do something, for this plan
    overview: Option<(crate::plan::Plan, Vec<usize>)>,
    notes: Vec<String>,
    reboot: bool,
    restart_at: Option<Instant>,
    waiting_internet: bool,
    /// (server, user, password) typed in the start dialog
    passwords: Vec<(String, String, String)>,
    tx: Sender<Event>,
    rx: Receiver<Event>,
    p: Palette,
    source: theme::Source,
    theme_checked: Instant,
    hwnd: isize,
    /// The theme chosen in the settings.
    look: crate::look::Look,
    about: bool,
    dialog: Option<Dialog>,
    close_warned: bool,
    /// The page and the height of its content the window was last made taller for: it grows again only for another
    /// page or more content, never against a size the user chose.
    fit: (usize, f32),
    /// the run ended before a restart – HeMiMizer continues later, so it must not remove itself
    resume_pending: bool,
    removed: bool,
    fresh: bool,
    /// the installers of the drivers (chipset, graphics) chosen on the start page
    driver_paths: [String; 2],
    /// downloads that failed: (id, name, error, file chosen by hand)
    need_files: Option<Vec<(String, String, String, String)>>,
    /// The backup: the items, which are on, their results, what it does now.
    backup_items: Vec<crate::backup::Item>,
    /// programs HeMiMizer does not install whose settings are on this PC (Adobe, DaVinci Resolve…)
    found_apps: Vec<&'static str>,
    /// packing the backup into a .zip: None = not asked, Some(None) = packing, Some(Some(result)) = done
    pack: Job<String>,
    /// the password of the backup, typed twice on its last page (empty = not protected), and how the encryption went
    seal_pw: String,
    seal_pw2: String,
    sealed: Option<Result<String, String>>,
    /// a protected backup at the start: the password typed, and the unlocking (None = not yet, Some(None) = running)
    unlock_pw: String,
    unlock: Job<()>,
    /// this PC has Wi-Fi networks saved (the backup offers them)
    has_wifi: bool,
    /// the page "Make a Windows USB stick"
    usb: usb_page::UsbUi,
    /// the page "Make a custom Windows ISO"
    iso: iso_page::IsoUi,
    /// the page "Download Windows"
    dl: dl_page::DlUi,
    /// a newer HeMiMizer on GitHub (asked at the start, unless switched off or HeMi Launcher keeps it up to date)
    upd: crate::selfupdate::Shared,
    /// when GitHub was last asked (None = not asked in this run: no checks later either, as after a restart)
    upd_asked: Option<Instant>,
    backup_on: Vec<bool>,
    backup_done: Vec<Option<Result<String, String>>>,
    backup_now: Option<usize>,
    backup_log: String,
    btx: Sender<crate::backup::Event>,
    brx: Receiver<crate::backup::Event>,
    /// The installers of the backup (for the setup page).
    offline: usize,
    /// The choices of the wizard; `plan_fresh`: not yet filled with what was found on this PC.
    plan: crate::plan::Plan,
    plan_fresh: bool,
    /// the wizard runs before a backup (else on the new PC)
    wizard_backup: bool,
    /// the start page was reached through the wizard (Back returns to it)
    start_via_wizard: bool,
    /// the network drives of this PC, shown in the backup (found when the backup page opens)
    found_drives: Vec<(String, String)>,
    /// the folder the backup goes to (empty = the folder of HeMiMizer.exe)
    save_to: String,
    /// the search on the page of the programs
    search: String,
    /// the sections folded (by their titles)
    folded: std::collections::HashSet<String>,
    /// how the single settings of Windows are on this PC (tweaks::ALL in order), read once before a backup
    this_pc: Option<Vec<Option<bool>>>,
    /// the furthest page of the wizard reached (its steps on top go back to any of them)
    reached: usize,
    // ---- the window (GPUI)
    focus: FocusHandle,
    /// the page (it scrolls)
    scroll: ScrollHandle,
    /// the text fields by their keys (made when first shown), and what they report
    fields: HashMap<String, Entity<InputState>>,
    subs: Vec<Subscription>,
    /// the open menu of a text field
    menu: Option<ui::PopupMenu>,
    /// the open combo box: its id, the row reached by typing or the arrows, its items and what a choice does
    dd_open: Option<&'static str>,
    dd_lit: Option<usize>,
    dd_items: Vec<String>,
    dd_pick: Option<OnChoose>,
    dd_scroll: ScrollHandle,
    /// the window closes for good (asked once while something runs)
    closing: bool,
}

impl HeMiMizerApp {
    pub fn new(mode: Mode, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let look = crate::look::Look::load();
        let source = theme::read_source(look.theme);
        let p = theme::palette(&source);
        let hwnd = window_hwnd(window);
        theme::style_window(hwnd, &p);
        apply_component_theme(&p, cx);
        let steps = steps::all();
        let chosen: Vec<usize> = if mode == Mode::Resume {
            let ids = steps::pending_resume();
            (0..steps.len())
                .filter(|&i| ids.iter().any(|id| id == steps[i].id))
                .collect()
        } else {
            (0..steps.len()).collect()
        };
        // the NAS: one row per server, the user as captured (or as saved in Windows)
        let mut passwords: Vec<(String, String, String)> = Vec::new();
        for d in config::drives() {
            let s = d.server();
            if !passwords.iter().any(|(x, _, _)| *x == s) {
                let user = programs::saved_user(&s)
                    .filter(|u| !u.is_empty())
                    .unwrap_or(d.user.clone());
                passwords.push((s, user, String::new()));
            }
        }
        let (btx, brx) = channel();
        let (tx, rx) = channel();
        // the threads, the language and the theme: looked at often while something runs, else seldom
        cx.spawn_in(window, async move |this, cx| {
            loop {
                let Ok(fast) = this.update_in(cx, |app, window, cx| app.tick(window, cx)) else {
                    break;
                };
                // a wake from a thread is seen within 40 ms while it works, within 250 ms otherwise
                let steps = if fast { 2 } else { 6 };
                for _ in 0..steps {
                    cx.background_executor()
                        .timer(Duration::from_millis(40))
                        .await;
                    if DIRTY.load(Ordering::Relaxed) {
                        break;
                    }
                }
            }
        })
        .detach();
        // × while something runs: asked first
        let weak = cx.weak_entity();
        window.on_window_should_close(cx, move |window, cx| {
            weak.update(cx, |app, cx| app.close_requested(window, cx))
                .unwrap_or(true)
        });
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        let mut app = HeMiMizerApp {
            scroll_top: false,
            steps,
            chosen,
            phase: if crate::crypto::locked() {
                Phase::Unlock
            } else {
                Phase::Choose
            },
            done: 0,
            current: None,
            log_line: String::new(),
            failures: Vec::new(),
            failed_steps: Vec::new(),
            overview: None,
            notes: Vec::new(),
            reboot: false,
            restart_at: None,
            waiting_internet: false,
            passwords,
            tx,
            rx,
            p,
            source,
            theme_checked: Instant::now(),
            hwnd,
            look,
            about: false,
            dialog: None,
            close_warned: false,
            fit: (usize::MAX, 0.0),
            resume_pending: false,
            removed: false,
            fresh: mode == Mode::Normal,
            driver_paths: [
                drivers::found(drivers::Kind::Chipset)
                    .map(|p| p.display().to_string())
                    .unwrap_or_default(),
                drivers::found(drivers::Kind::Graphics)
                    .map(|p| p.display().to_string())
                    .unwrap_or_default(),
            ],
            need_files: None,
            backup_on: {
                let saved = crate::backup::saved_choice();
                crate::backup::items()
                    .iter()
                    .map(|i| saved.iter().any(|s| s == i.id))
                    .collect()
            },
            backup_done: crate::backup::items().iter().map(|_| None).collect(),
            backup_items: crate::backup::items(),
            found_apps: crate::appdata::ALL
                .iter()
                .filter(|d| d.found_only() && crate::appdata::present(d.id))
                .map(|d| d.id)
                .collect(),
            pack: Default::default(),
            seal_pw: String::new(),
            seal_pw2: String::new(),
            sealed: None,
            unlock_pw: String::new(),
            unlock: Default::default(),
            has_wifi: config::has_wifi(),
            usb: usb_page::UsbUi::new(),
            iso: iso_page::IsoUi::new(),
            dl: dl_page::DlUi::new(),
            upd: crate::selfupdate::new(),
            upd_asked: None,
            backup_now: None,
            backup_log: String::new(),
            btx,
            brx,
            offline: crate::backup::offline().len(),
            plan: crate::plan::Plan::load().unwrap_or_default(),
            plan_fresh: crate::plan::Plan::load().is_none(),
            wizard_backup: true,
            start_via_wizard: false,
            found_drives: Vec::new(),
            save_to: config::exe_dir().display().to_string(),
            search: String::new(),
            folded: [
                "Privacy and AI",
                "Taskbar and Start",
                "File Explorer",
                "System and games",
                "Updates and runtimes",
                "For developers",
                "ArtCraft – free creative apps",
            ]
            .into_iter()
            .map(String::from)
            .collect(),
            this_pc: None,
            reached: 0,
            focus,
            scroll: ScrollHandle::new(),
            fields: HashMap::new(),
            subs: Vec::new(),
            menu: None,
            dd_open: None,
            dd_lit: None,
            dd_items: Vec::new(),
            dd_pick: None,
            dd_scroll: ScrollHandle::new(),
            closing: false,
        };
        // the settings of the programs: on when they are on this PC (they are offered only for the programs chosen)
        for (i, it) in app.backup_items.iter().enumerate() {
            // on when its settings are on this PC (a program not on it has nothing to take)
            if crate::appdata::find(it.id).is_some() {
                app.backup_on[i] = crate::appdata::present(it.id);
            }
        }
        if mode == Mode::Resume {
            app.start();
        } else if !app.look.no_updates && !crate::selfupdate::launcher_present() {
            // a newer HeMiMizer, offered on the first page (never while it works after a restart)
            app.check_updates();
        }
        app
    }

    /// Asks GitHub for a newer HeMiMizer in the background (the window is not held up).
    fn check_updates(&mut self) {
        self.upd_asked = Some(Instant::now());
        // a download running or a failure shown stays as it is
        if !matches!(
            *self.upd.lock().unwrap(),
            crate::selfupdate::State::None | crate::selfupdate::State::Available { .. }
        ) {
            return;
        }
        crate::selfupdate::check(self.upd.clone(), wake);
    }

    /// While HeMiMizer runs, GitHub is asked again as often as Settings → Updates says (a changed choice counts at once).
    fn follow_updates(&mut self) {
        if self.look.no_updates {
            return;
        }
        let (Some(asked), Some(every)) = (self.upd_asked, self.look.update_interval()) else {
            return;
        };
        if asked.elapsed() >= every {
            if crate::selfupdate::launcher_present() {
                // HeMi Launcher came meanwhile: it keeps HeMiMizer up to date
                self.upd_asked = Some(Instant::now());
            } else {
                self.check_updates();
            }
        }
    }

    fn start(&mut self) {
        // a password left empty: the one saved in Windows is used (if there is one)
        let passwords: Vec<_> = self
            .passwords
            .iter()
            .filter(|(_, u, p)| !u.is_empty() && !p.is_empty())
            .cloned()
            .collect();
        if self.fresh {
            steps::fresh_start();
            let path = |s: &String| {
                (!s.trim().is_empty()).then(|| std::path::PathBuf::from(s.trim().trim_matches('"')))
            };
            drivers::set_chosen(drivers::Kind::Chipset, path(&self.driver_paths[0]));
            drivers::set_chosen(drivers::Kind::Graphics, path(&self.driver_paths[1]));
        }
        self.phase = Phase::Running;
        self.done = 0;
        self.failures.clear();
        self.failed_steps.clear();
        self.notes.clear();
        steps::run(self.chosen.clone(), passwords, self.tx.clone(), wake);
    }

    /// The messages of the threads; true when something came.
    fn poll(&mut self) -> bool {
        let mut changed = false;
        while let Ok(ev) = self.brx.try_recv() {
            changed = true;
            match ev {
                crate::backup::Event::Start(i) => {
                    self.backup_now = Some(i);
                    self.backup_log.clear();
                }
                crate::backup::Event::Log(t) => self.backup_log = t,
                crate::backup::Event::Done(i, r) => self.backup_done[i] = Some(r),
                crate::backup::Event::Sealed(r) => self.sealed = Some(r),
                crate::backup::Event::Finished => {
                    self.backup_now = None;
                    self.phase = Phase::BackedUp;
                    // a backup in another folder: HeMiMizer goes along, the setup is started from there
                    let to = config::save_to();
                    if to != config::exe_dir()
                        && let Ok(exe) = std::env::current_exe()
                        && let Err(e) = std::fs::copy(&exe, to.join("HeMiMizer.exe"))
                    {
                        sys::log(&format!("copy HeMiMizer.exe to {}: {e}", to.display()));
                    }
                    self.offline = crate::backup::offline().len();
                }
            }
        }
        while let Ok(ev) = self.rx.try_recv() {
            changed = true;
            match ev {
                Event::Start(i) => {
                    self.current = Some(i);
                    self.log_line.clear();
                }
                Event::Log(t) => self.log_line = t,
                Event::Note(t) => self.notes.push(t),
                Event::Internet(on) => self.waiting_internet = on,
                Event::NeedFiles(list) => {
                    self.need_files = Some(
                        list.into_iter()
                            .map(|(i, n, e)| (i, n, e, String::new()))
                            .collect(),
                    )
                }
                Event::Done(i, r) => {
                    self.done += 1;
                    if let Err(e) = r {
                        self.failures.push((self.steps[i].title().to_string(), e));
                        self.failed_steps.push(i);
                    }
                }
                // put off until the internet: counted when it runs again
                Event::Later(i) => {
                    self.log_line = format!(
                        "{} – {}",
                        self.steps[i].title(),
                        tr(
                            "after the internet is connected",
                            "až po připojení k internetu"
                        )
                    )
                }
                Event::Finished { reboot, resume } => {
                    self.phase = Phase::Finished;
                    self.reboot = reboot;
                    self.current = None;
                    self.log_line.clear();
                    self.waiting_internet = false;
                    self.resume_pending = resume;
                    if resume {
                        self.restart_at = Some(Instant::now() + Duration::from_secs(RESTART_DELAY));
                    }
                }
            }
        }
        changed
    }

    /// Light / dark or the accent color changed (in Windows or in HeMiDock): the new colours at once.
    fn follow_theme(&mut self, cx: &mut App) -> bool {
        if self.theme_checked.elapsed() < Duration::from_secs(2) {
            return false;
        }
        self.theme_checked = Instant::now();
        let source = theme::read_source(self.look.theme);
        if source == self.source {
            return false;
        }
        self.source = source;
        self.p = theme::palette(&source);
        theme::style_window(self.hwnd, &self.p);
        apply_component_theme(&self.p, cx);
        true
    }

    // ------------------------------------------------------------------ the window

    /// A click that does `a`.
    fn on(cx: &Context<Self>, a: Action) -> impl Fn(&ClickEvent, &mut Window, &mut App) + 'static {
        cx.listener(move |this: &mut Self, _: &ClickEvent, window, cx| {
            this.act(vec![a.clone()], window, cx)
        })
    }

    /// A click that changes the state of the window directly (the boxes of the pages of the tools).
    fn with(
        cx: &Context<Self>,
        f: impl Fn(&mut Self) + 'static,
    ) -> impl Fn(&ClickEvent, &mut Window, &mut App) + 'static {
        cx.listener(move |this: &mut Self, _: &ClickEvent, _, cx| {
            f(this);
            cx.notify();
        })
    }

    /// A text field (made the first time it is shown, with `value`): its changes go to the state of the window
    /// (`set_field`); the right click opens the menu of text fields in the look of Windows 11.
    #[allow(clippy::too_many_arguments)]
    fn field(
        &mut self,
        key: &str,
        value: &str,
        hint: &str,
        masked: bool,
        enabled: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let state = match self.fields.get(key) {
            Some(s) => s.clone(),
            None => {
                let (hint, value) = (hint.to_string(), value.to_string());
                let state = cx.new(|cx| {
                    let mut s = InputState::new(window, cx)
                        .placeholder(hint)
                        .masked(masked)
                        .context_menu(false);
                    s.set_value(value, window, cx);
                    s
                });
                let k = key.to_string();
                self.subs.push(cx.subscribe_in(
                    &state,
                    window,
                    move |this, state, e: &InputEvent, window, cx| match e {
                        InputEvent::Change => {
                            let v = state.read(cx).value().to_string();
                            this.set_field(&k, v);
                            cx.notify();
                        }
                        InputEvent::PressEnter { .. } => this.field_enter(&k, window, cx),
                        _ => {}
                    },
                ));
                self.fields.insert(key.to_string(), state.clone());
                state
            }
        };
        let menu_state = state.clone();
        div()
            .id(SharedString::from(format!("field-{key}")))
            .min_w_0()
            .when(!enabled, |d| d.opacity(0.5))
            .child(Input::new(&state).cleanable(false).disabled(!enabled))
            .when(enabled, |d| {
                d.on_mouse_down(
                    MouseButton::Right,
                    cx.listener(move |this, e: &MouseDownEvent, _, cx| {
                        this.dd_open = None;
                        this.menu = Some(ui::field_menu(e.position, &menu_state, cx));
                        cx.notify();
                    }),
                )
            })
    }

    /// The value of a text field written by the window (Browse, a default): shown in the field too.
    fn put_field(&mut self, key: &str, value: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.set_field(key, value.to_string());
        if let Some(s) = self.fields.get(key) {
            let v = value.to_string();
            s.update(cx, |s, cx| s.set_value(v, window, cx));
        }
    }

    /// A text field changed: its value into the state of the window.
    fn set_field(&mut self, key: &str, v: String) {
        let index = |prefix: &str| key.strip_prefix(prefix).and_then(|n| n.parse::<usize>().ok());
        match key {
            "unlock_pw" => self.unlock_pw = v,
            "search" => self.search = v,
            "seal_pw" => self.seal_pw = v,
            "seal_pw2" => self.seal_pw2 = v,
            "pc_name" => self.plan.pc_name = v,
            "save_to" => self.save_to = v,
            _ if key.starts_with("drv") => {
                if let Some(i) = index("drv").filter(|i| *i < 2) {
                    self.driver_paths[i] = v;
                }
            }
            _ if key.starts_with("need") => {
                if let (Some(i), Some(list)) = (index("need"), self.need_files.as_mut())
                    && let Some(row) = list.get_mut(i)
                {
                    row.3 = v;
                }
            }
            _ if key.starts_with("pwuser") => {
                if let Some(row) = index("pwuser").and_then(|i| self.passwords.get_mut(i)) {
                    row.1 = v;
                }
            }
            _ if key.starts_with("pwpass") => {
                if let Some(row) = index("pwpass").and_then(|i| self.passwords.get_mut(i)) {
                    row.2 = v;
                }
            }
            _ if key.starts_with("usb_") => self.usb.set_field(key, v),
            _ if key.starts_with("iso_") => self.iso.set_field(key, v),
            _ if key.starts_with("dl_") => self.dl.set_field(key, v),
            _ => {}
        }
    }

    /// Enter in a text field.
    fn field_enter(&mut self, key: &str, window: &mut Window, cx: &mut Context<Self>) {
        if key == "unlock_pw" && !self.unlock_pw.is_empty() {
            self.act(vec![Action::Unlock], window, cx);
        } else if key.starts_with("pwpass") {
            self.act(vec![Action::Start], window, cx);
        }
    }

    /// A combo box: its list opens below it; a letter typed jumps in it, Enter and the arrows choose (keys below).
    #[allow(clippy::too_many_arguments)]
    fn dropdown(
        &mut self,
        id: &'static str,
        current: usize,
        items: &[&str],
        width: f32,
        cx: &mut Context<Self>,
        choose: impl Fn(usize) -> Action + 'static,
    ) -> Div {
        let choose: OnChoose = Rc::new(choose);
        let open = self.dd_open == Some(id);
        if open {
            self.dd_items = items.iter().map(|s| s.to_string()).collect();
            self.dd_pick = Some(choose.clone());
        }
        let lit = self.dd_lit;
        ui::dropdown(
            id,
            &self.p,
            current,
            items,
            width,
            open.then_some((lit, &self.dd_scroll)),
            Self::on(cx, Action::Dropdown((!open).then_some(id))),
            cx.listener(|this, _: &MouseDownEvent, _, cx| {
                this.dd_open = None;
                cx.notify();
            }),
            {
                let pick = cx.listener(move |this, i: &usize, window, cx| {
                    this.dd_open = None;
                    this.act(vec![choose(*i)], window, cx);
                });
                move |i: usize, window: &mut Window, cx: &mut App| pick(&i, window, cx)
            },
        )
    }

    fn header(&self, cx: &mut Context<Self>) -> Div {
        let p = self.p;
        // back to the first page from the backup and from the start of the setup
        let back_to_choose = !self.about
            && ((matches!(
                self.phase,
                Phase::BackedUp | Phase::Start | Phase::Wizard(_)
            ) && self.fresh)
                || (self.phase == Phase::Usb && !self.usb.running())
                || (self.phase == Phase::Iso && !self.iso.running())
                || (self.phase == Phase::Download && !self.dl.running()));
        let back = match self.phase {
            _ if self.about => Action::About(false),
            // the wizard page by page; the start goes back to its last page
            Phase::Wizard(_) | Phase::Start => Action::Prev,
            _ => Action::Go(Phase::Choose),
        };
        let title = if self.about {
            tr("Settings", "Nastavení")
        } else {
            match self.phase {
                Phase::Wizard(page) => self.page_title(page),
                Phase::BackingUp | Phase::BackedUp => tr("Back up this PC", "Zálohovat toto PC"),
                Phase::Start => tr("Set up this PC", "Nastavit toto PC"),
                Phase::Unlock => "Protected backup",
                Phase::Usb => "Windows USB stick",
                Phase::Iso => "Custom Windows ISO",
                Phase::Download => "Download Windows",
                _ => "HeMiMizer",
            }
        };
        let top = row(40.0)
            .when(self.about || back_to_choose, |d| {
                d.child(
                    Btn::new("back", "")
                        .icon(glyph::BACK)
                        .subtle()
                        .render(&p, Self::on(cx, back)),
                )
            })
            .child(ui::title(title, p.text).flex_1().min_w_0().truncate())
            .when(!self.about, |d| {
                d.child(
                    Btn::new("settings", "")
                        .icon(glyph::SETTINGS)
                        .subtle()
                        .tip(tr("Settings", "Nastavení"))
                        .render(&p, Self::on(cx, Action::About(true))),
                )
            });
        let mut head = div().flex().flex_col().child(top);
        if let (Phase::Wizard(page), false) = (self.phase, self.about) {
            head = head.child(div().h(px(10.0))).child(self.stepper(page, cx)).child(div().h(px(12.0)));
        } else {
            head = head.child(div().h(px(18.0)));
        }
        head
    }

    /// Settings, as in the other HeMi apps: the theme, then About with the links side by side.
    fn about_page(&mut self, cx: &mut Context<Self>) -> Div {
        let p = self.p;
        let theme_dd = self.dropdown(
            "theme",
            self.look.theme as usize,
            &["Automatic", "Light", "Dark"],
            220.0,
            cx,
            |i| Action::SetTheme(i as u8),
        );
        let mut page = div()
            .flex()
            .flex_col()
            .gap(px(4.0))
            .child(section(&p, "Appearance"))
            .child(card(&p).child(row(44.0).child(text("Theme", 14.0, p.text).flex_1()).child(theme_dd)))
            .child(div().h(px(10.0)))
            .child(section(&p, "Updates"));
        if crate::selfupdate::launcher_present() {
            page = page.child(card(&p).child(
                row(52.0).child(two_lines(&p, "Updates", "HeMi Launcher keeps HeMiMizer up to date.")),
            ));
        } else {
            page = page.child(
                card(&p).child(
                    row(52.0)
                        .child(two_lines(
                            &p,
                            tr("Look for new versions automatically", "Automaticky hledat nové verze"),
                            tr(
                                "Asks GitHub for the newest release and offers it on the first page.",
                                "Zeptá se GitHubu na nejnovější verzi a nabídne ji na první stránce.",
                            ),
                        ))
                        .child(ui::toggle(
                            "updates",
                            &p,
                            !self.look.no_updates,
                            Self::on(cx, Action::SetUpdates(self.look.no_updates)),
                        )),
                ),
            );
            // how often: only while the automatic updates are on
            if !self.look.no_updates {
                let names = [
                    tr("Only at the start", "Jen při spuštění"),
                    tr("Every hour", "Každou hodinu"),
                    tr("Every 3 hours", "Každé 3 hodiny"),
                    tr("Every 6 hours", "Každých 6 hodin"),
                    tr("Once a day", "Jednou denně"),
                ];
                let hours = crate::look::UPDATE_HOURS;
                let now = hours
                    .iter()
                    .position(|&h| h == self.look.update_hours)
                    .unwrap_or(3);
                let dd = self.dropdown("update-hours", now, &names, 220.0, cx, move |i| {
                    Action::SetUpdateHours(hours.get(i).copied().unwrap_or(24))
                });
                page = page.child(
                    card(&p).child(row(44.0).child(text(tr("How often", "Jak často"), 14.0, p.text).flex_1()).child(dd)),
                );
            }
        }
        page = page
            .child(div().h(px(10.0)))
            .child(section(&p, "Troubleshooting"))
            .child(
                card(&p).child(
                    row(52.0)
                        .child(two_lines(
                            &p,
                            "Logging",
                            "Writes what HeMiMizer does to log.txt (no passwords, no user folders). Off by default.",
                        ))
                        .child(ui::toggle(
                            "logging",
                            &p,
                            self.look.logging || cfg!(debug_assertions),
                            Self::on(cx, Action::SetLogging(!self.look.logging)),
                        )),
                ),
            )
            .child(
                card(&p).child(
                    row(44.0)
                        .child(
                            Btn::new("open-log", "Open log")
                                .enabled(sys::log_path().is_file())
                                .render(&p, Self::on(cx, Action::OpenLog)),
                        )
                        .child(
                            Btn::new("open-folder", "Open app folder")
                                .render(&p, Self::on(cx, Action::OpenSettingsFolder)),
                        ),
                ),
            )
            .child(div().h(px(10.0)))
            .child(section(&p, "About"));
        let value = |label: &str, value: &str| {
            card(&p).child(
                row(44.0)
                    .child(text(label.to_string(), 14.0, p.text).flex_1())
                    .child(text(value.to_string(), 14.0, p.text2)),
            )
        };
        let link = |a: Action| -> ui::OnClick { Box::new(Self::on(cx, a)) };
        page.child(value("Author", "Richard Hemala"))
            .child(value("Version", env!("CARGO_PKG_VERSION")))
            .child(card(&p).child(ui::button_row(
                &p,
                vec![
                    ("GitHub".into(), REPO.into(), link(Action::Open(REPO.into()))),
                    ("Report a problem".into(), "".into(), link(Action::Open(format!("{REPO}/issues")))),
                    ("Licenses".into(), "".into(), link(Action::OpenLicences)),
                ],
            )))
    }

    /// A path field with Browse (the installers of the drivers, files that failed to download).
    #[allow(clippy::too_many_arguments)]
    fn path_row(
        &mut self,
        key: &str,
        value: &str,
        hint: &str,
        browse: Action,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let p = self.p;
        let field = self.field(key, value, hint, false, true, window, cx);
        row(36.0)
            .child(field.flex_1())
            .child(
                Btn::new(SharedString::from(format!("browse-{key}")), tr("Browse…", "Procházet…"))
                    .render(&p, Self::on(cx, browse)),
            )
    }

    /// A newer HeMiMizer: offered on top of the first page, with the progress of its download.
    fn update_bar(&self, cx: &mut Context<Self>) -> Option<Div> {
        let p = self.p;
        let state = self.upd.lock().unwrap().clone();
        let body = match &state {
            crate::selfupdate::State::None => return None,
            crate::selfupdate::State::Available { version, .. } => row(48.0)
                .child(two_lines(
                    &p,
                    &format!("HeMiMizer {version} is out"),
                    "Downloaded from GitHub, checked and started in place of this one.",
                ))
                .child(Btn::new("self-update", "Update").accent().render(&p, Self::on(cx, Action::SelfUpdate))),
            crate::selfupdate::State::Downloading(done, total) => {
                let f = if *total > 0 {
                    *done as f32 / *total as f32
                } else {
                    0.0
                };
                row(48.0).child(
                    div()
                        .flex_1()
                        .flex()
                        .flex_col()
                        .gap(px(8.0))
                        .child(text("Downloading the new HeMiMizer…", 14.0, p.text))
                        .child(ui::progress(&p, f)),
                )
            }
            crate::selfupdate::State::Failed(e) => row(48.0).child(two_lines(&p, "The update did not work", e)),
        };
        Some(
            card(&p).child(
                row(48.0)
                    .gap(px(12.0))
                    .child(ui::glyph_el(glyph::DOWNLOAD, 20.0, p.accent_text))
                    .child(body.flex_1()),
            ),
        )
    }

    /// A big card that is a button: an icon, a title and a line under it.
    fn big_card(
        &self,
        id: &'static str,
        g: char,
        title: &str,
        detail: &str,
        go: Action,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let p = self.p;
        div()
            .id(id)
            .w_full()
            .bg(p.card)
            .border_1()
            .border_color(p.card_stroke)
            .rounded(px(ui::CARD_RADIUS))
            .pl(px(20.0))
            .pr(px(18.0))
            .py(px(14.0))
            .cursor_pointer()
            .hover(move |s| s.border_color(p.accent))
            .on_click(Self::on(cx, go))
            .child(
                row(64.0)
                    .gap(px(16.0))
                    .child(ui::glyph_el(g, 28.0, p.accent_text).flex_none())
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .gap(px(3.0))
                            .child(ui::semibold(title.to_string(), 17.0, p.text))
                            .child(text(detail.to_string(), 13.0, p.text2)),
                    ),
            )
    }

    /// The first page: before a reinstall (backup) or after it (setup).
    fn choose_page(&self, cx: &mut Context<Self>) -> Div {
        let p = self.p;
        // with a backup the choices are made already; without one the wizard asks here
        let planned = crate::plan::Plan::load().is_some();
        div()
            .flex()
            .flex_col()
            .gap(px(6.0))
            .when_some(self.update_bar(cx), |d, bar| d.child(bar).child(div().h(px(4.0))))
            .child(self.big_card(
                "backup",
                glyph::SAVE,
                "Back up this PC",
                "Before reinstalling: choose what the new Windows gets, and save your settings (and the installers, if you like) into HeMiMizer's folder.",
                Action::StartWizard(true),
                cx,
            ))
            .child(self.big_card(
                "setup",
                glyph::PC,
                "Set up this PC",
                if planned {
                    "After reinstalling: drivers, programs and settings as chosen in the backup."
                } else {
                    "After reinstalling, without a backup: choose drivers and programs, then HeMiMizer installs them and sets up Windows."
                },
                if planned {
                    Action::Go(Phase::Start)
                } else {
                    Action::StartWizard(false)
                },
                cx,
            ))
            .child(div().h(px(8.0)))
            .child(section(&p, "Tools"))
            .child(self.big_card(
                "usb",
                glyph::USB,
                "Make a Windows USB stick",
                "From a Windows 10 or 11 ISO, for UEFI or BIOS – with your choices for the installation (no TPM check, a local account…).",
                Action::UsbOpen,
                cx,
            ))
            .child(self.big_card(
                "iso",
                glyph::DISC,
                "Make a custom Windows ISO",
                "A Windows 11 ISO without ads and extra apps – the easy choice, or choose yourself what goes, what stays and what is added.",
                Action::IsoOpen,
                cx,
            ))
            .child(self.big_card(
                "download",
                glyph::DOWNLOAD,
                "Download Windows",
                "The ISO of Windows 11 or 10 in your language.",
                Action::DlOpen,
                cx,
            ))
    }

    /// A small rounded tile with an icon in the accent color.
    fn icon_tile(p: &Palette, g: char, size: f32) -> Div {
        div()
            .flex_none()
            .size(px(size))
            .rounded(px(8.0))
            .bg(theme::mix(p.card, p.accent, 0.20))
            .flex()
            .items_center()
            .justify_center()
            .child(ui::glyph_el(g, size * 0.5, p.accent_text))
    }

    /// A card that switches something on or off – the whole card is the switch: an optional icon, the title with
    /// small tags, a line under it and the toggle on the right.
    #[allow(clippy::too_many_arguments)]
    fn choice_card(
        id: impl Into<ElementId>,
        p: &Palette,
        icon: Option<char>,
        title: &str,
        full: &str,
        tags: &[(String, Color32)],
        on: bool,
        click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Stateful<Div> {
        let p = *p;
        // a short line on the card; the whole text with an "i" when the mouse is over it
        let (line, more) = short_line(full);
        let tip = SharedString::from(full.to_string());
        let mut title_row = div()
            .flex()
            .flex_row()
            .items_center()
            .gap(px(6.0))
            .min_w_0()
            .child(ui::line(title.to_string(), 14.0, p.text));
        if more {
            title_row = title_row.child(ui::glyph_el(glyph::INFO, 12.0, p.text3).flex_none());
        }
        for (t, c) in tags {
            title_row = title_row.child(text(t.clone(), 11.5, *c).flex_none().whitespace_nowrap());
        }
        div()
            .id(id)
            .w_full()
            .min_w_0()
            .bg(if on {
                theme::mix(p.card, p.accent, 0.07)
            } else {
                p.card
            })
            .border_1()
            .border_color(if on {
                theme::mix(p.card_stroke, p.accent, 0.40)
            } else {
                p.card_stroke
            })
            .rounded(px(ui::CARD_RADIUS))
            .pl(px(12.0))
            .pr(px(14.0))
            .py(px(7.0))
            .cursor_pointer()
            .hover(move |s| s.border_color(p.accent))
            .on_click(click)
            .when(more, |d| {
                d.tooltip(move |window, cx| Tooltip::new(tip.clone()).build(window, cx))
            })
            .child(
                row(36.0)
                    .when_some(icon, |d, g| d.child(Self::icon_tile(&p, g, 32.0)))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .gap(px(1.0))
                            .child(title_row)
                            .when(!line.is_empty(), |d| d.child(ui::line(line.to_string(), 12.0, p.text2))),
                    )
                    .child(ui::toggle_look(&p, on)),
            )
    }

    /// The head of a section that folds: an arrow, an icon, the title and how many are on; a click folds or unfolds it.
    /// Returns it and whether it is open.
    #[allow(clippy::too_many_arguments)]
    fn fold_head(
        &self,
        icon: Option<char>,
        title: &str,
        on: usize,
        all: usize,
        force_open: bool,
        cx: &mut Context<Self>,
    ) -> (Stateful<Div>, bool) {
        let p = self.p;
        let open = force_open || !self.folded.contains(title);
        let arrow = if open {
            glyph::CHEVRON_DOWN
        } else {
            glyph::CHEVRON_RIGHT
        };
        let head = div()
            .id(SharedString::from(format!("fold-{title}")))
            .w_full()
            .min_h(px(30.0))
            .flex()
            .flex_row()
            .items_center()
            .gap(px(6.0))
            .when(!force_open, |d| {
                d.cursor_pointer().on_click(Self::on(cx, Action::Fold(title.to_string())))
            })
            .child(ui::glyph_el(arrow, 10.0, p.text2))
            .when_some(icon, |d, g| d.child(ui::glyph_el(g, 15.0, p.accent_text)))
            .child(ui::semibold(title.to_string(), 14.0, p.text))
            // how many are on, as a small pill
            .child(
                div()
                    .flex_none()
                    .px(px(7.0))
                    .py(px(1.0))
                    .rounded(px(9.0))
                    .bg(if on > 0 {
                        p.accent
                    } else {
                        theme::mix(p.card, p.text3, 0.25)
                    })
                    .child(text(
                        format!("{on} of {all}"),
                        11.5,
                        if on > 0 { p.on_accent } else { p.text2 },
                    )),
            );
        (head, open)
    }

    /// Cards in two columns (a long list fits on one screen).
    fn pick_grid(
        &self,
        items: &[&'static crate::catalog::Item],
        icon: Option<char>,
        cx: &mut Context<Self>,
    ) -> Div {
        let p = self.p;
        two_columns(items.iter().map(|item| {
            let on = self.plan.has(item.id);
            Self::choice_card(
                SharedString::from(format!("pick-{}", item.id)),
                &p,
                icon,
                item.name,
                item.line,
                &[],
                on,
                Self::on(cx, Action::Pick(item.id, !on)),
            )
            .into_any_element()
        }))
    }

    /// The pages of this wizard: the settings and own folders only before a backup. (The license terms are accepted
    /// at the setup, when the programs are installed.)
    fn pages(&self) -> Vec<Page> {
        let mut v = vec![Page::Hardware, Page::Browser, Page::Apps, Page::Windows];
        if self.wizard_backup {
            v.push(Page::Settings);
            v.push(Page::Folders);
        }
        v.push(Page::Save);
        v
    }

    fn page_title(&self, page: Page) -> &'static str {
        match page {
            Page::Hardware => "Drivers and the PC maker's software",
            Page::Browser => "Browser",
            Page::Apps => "Programs",
            Page::Windows => "What changes in Windows",
            Page::Settings => "Settings to take along",
            Page::Folders => "Your folders",
            Page::Save if self.wizard_backup => "Where to save the backup",
            Page::Save => "Last details",
        }
    }

    /// The name of a page in the steps on top.
    fn page_short(&self, page: Page) -> &'static str {
        match page {
            Page::Hardware => "Drivers",
            Page::Browser => "Browser",
            Page::Apps => "Programs",
            Page::Windows => "Windows",
            Page::Settings => "Take along",
            Page::Folders => "Folders",
            Page::Save if self.wizard_backup => "Save",
            Page::Save => "Finish",
        }
    }

    /// The Wi-Fi networks go into the backup (their passwords: only into a protected one).
    fn wifi_on(&self) -> bool {
        self.backup_item_on("wifi")
    }

    fn backup_item_on(&self, id: &str) -> bool {
        self.backup_items
            .iter()
            .position(|it| it.id == id)
            .is_some_and(|i| self.backup_on[i] && self.backup_visible(id))
    }

    /// Parts of the backup with saved logins (servers, user names, sometimes passwords): a warning without a password.
    fn logins_on(&self) -> bool {
        [
            "drives",
            "filezilla",
            "winscp",
            "putty",
            "thunderbird",
            "git",
        ]
        .iter()
        .any(|id| self.backup_item_on(id))
    }

    /// The password of the backup: typed the same twice (or none); the Wi-Fi passwords need one.
    fn seal_ok(&self) -> bool {
        self.seal_pw == self.seal_pw2 && (!self.wifi_on() || !self.seal_pw.is_empty())
    }

    /// A protected backup: the password, then its settings are opened (HeMiMizer starts again with them).
    fn unlock_page(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let p = self.p;
        let state = self.unlock.lock().unwrap().clone();
        let field = self.field("unlock_pw", "", "", true, state != Some(None), window, cx);
        div()
            .flex()
            .flex_col()
            .gap(px(10.0))
            .child(info_bar(
                &p,
                Tone::Caution,
                "This backup is protected with a password. Type it to set up this PC with it.",
                None,
            ))
            .child(
                card(&p).child(
                    div()
                        .py(px(4.0))
                        .flex()
                        .flex_col()
                        .gap(px(6.0))
                        .child(text("Backup password", 14.0, p.text))
                        .child(field),
                ),
            )
            .when(state == Some(None), |d| {
                d.child(
                    row(24.0)
                        .child(ui::spinner(&p, 16.0))
                        .child(text("Opening the backup…", 13.0, p.text2)),
                )
            })
            .when_some(
                match &state {
                    Some(Some(Err(e))) => Some(e.clone()),
                    _ => None,
                },
                |d, e| d.child(text(e, 13.0, p.critical)),
            )
            .child(text(
                "Forgot it? The backup cannot be opened without it – go on without the backup and choose everything again in the wizard.",
                12.0,
                p.text3,
            ))
    }

    /// Can Next / Back up go on from this page?
    fn page_ok(&self, page: Page) -> bool {
        match page {
            Page::Save => {
                crate::plan::valid_pc_name(&self.plan.pc_name)
                    && (!self.wizard_backup || (!self.save_to.trim().is_empty() && self.seal_ok()))
            }
            _ => true,
        }
    }

    /// The steps of the wizard as a line of circles: done ones with a tick, the current one bigger; a visited page is
    /// one click away.
    fn stepper(&self, page: Page, cx: &mut Context<Self>) -> Div {
        let p = self.p;
        let pages = self.pages();
        let cur = pages.iter().position(|x| *x == page).unwrap_or(0);
        let n = pages.len();
        let mut line = div().w_full().h(px(50.0)).flex().flex_row();
        for (i, pg) in pages.iter().enumerate() {
            let reach = i <= self.reached && i != cur;
            let half = |on: bool, show: bool| {
                div()
                    .flex_1()
                    .h(px(2.0))
                    .when(show, |d| d.bg(if on { p.accent } else { p.card_stroke }))
            };
            let fill = if i <= cur {
                p.accent
            } else if i <= self.reached {
                theme::mix(p.bg, p.accent, 0.30)
            } else {
                p.bg
            };
            let mark = if i < cur {
                ui::glyph_el(glyph::CHECK, 11.0, p.on_accent)
            } else {
                ui::semibold((i + 1).to_string(), 12.0, if i == cur { p.on_accent } else { p.text2 })
            };
            let dot = div()
                .size(px(22.0))
                .rounded_full()
                .bg(fill)
                .when(i > cur, |d| d.border_1().border_color(p.card_stroke))
                .flex()
                .items_center()
                .justify_center()
                .child(mark);
            let ring = div()
                .flex_none()
                .size(px(30.0))
                .rounded_full()
                .when(i == cur, |d| d.bg(theme::mix(p.bg, p.accent, 0.25)))
                .flex()
                .items_center()
                .justify_center()
                .child(dot);
            let label = if i == cur {
                ui::semibold(self.page_short(*pg), 12.0, p.text)
            } else {
                text(self.page_short(*pg), 12.0, p.text3)
            };
            let col = div()
                .id(("wizard-step", i))
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .items_center()
                .gap(px(4.0))
                .child(
                    div()
                        .w_full()
                        .flex()
                        .flex_row()
                        .items_center()
                        .child(half(i <= cur && i > 0, i > 0))
                        .child(ring)
                        .child(half(i < cur, i + 1 < n)),
                )
                .child(label.truncate())
                .when(reach, |d| {
                    d.cursor_pointer()
                        .hover(move |s| s.text_color(p.accent_text))
                        .on_click(Self::on(cx, Action::GoPage(*pg)))
                });
            line = line.child(col);
        }
        line
    }

    /// The programs chosen that are games (for the texts that depend on them).
    fn chosen_names(&self, ids: impl Iterator<Item = &'static str>) -> Vec<&'static str> {
        ids.filter(|id| self.plan.has(id))
            .filter_map(crate::catalog::find)
            .map(|i| i.name)
            .collect()
    }

    fn games_chosen(&self) -> Vec<&'static str> {
        self.chosen_names(crate::catalog::of_kind(crate::catalog::Kind::Games).map(|i| i.id))
    }

    /// The text of a step of Windows by what was chosen to install (else the text of the step).
    fn option_detail(&self, id: &str, base: &'static str) -> String {
        match id {
            "startup" => {
                "OneDrive and the other programs already in the startup list – the new programs start as ticked on the last page; all can be switched back on in Task Manager".into()
            }
            "runtimes" => {
                let games = self.games_chosen();
                if games.is_empty() {
                    "Visual C++, DirectX and .NET – many programs and games need them".into()
                } else {
                    format!("Visual C++, DirectX and .NET – {} and their games need them", games.join(", "))
                }
            }
            "microsoft-apps" if self.plan.has("teams") => format!("{base} – Microsoft Teams stays, you chose it"),
            "xbox-apps" if !self.games_chosen().is_empty() => "The Xbox app and Game Bar – keep them if you play games from the Xbox app or Game Pass".into(),
            _ => base.to_string(),
        }
    }

    /// The tags of a single setting: good for the programs chosen, and how it is on this PC now (before a backup).
    fn tweak_tags(&self, index: usize, id: &str) -> Vec<(String, Color32)> {
        let p = self.p;
        let mut tags = Vec::new();
        if ["games", "game-dvr", "mouse"].contains(&id) && !self.games_chosen().is_empty() {
            tags.push(("Good for games".to_string(), p.accent_text));
        }
        if let Some(Some(now)) = self.this_pc.as_ref().and_then(|v| v.get(index)) {
            tags.push(if *now {
                ("This PC: on".to_string(), p.success)
            } else {
                ("This PC: off".to_string(), p.text3)
            });
        }
        tags
    }

    /// The ids switched on by a preset of the page Windows: 0 = recommended, 1 = like this PC, 2 = nothing.
    fn preset_ids(&self, preset: u8) -> Vec<String> {
        match preset {
            0 => crate::options::defaults(),
            1 => {
                let mut v = crate::options::defaults();
                if let Some(now) = &self.this_pc {
                    for (t, n) in crate::tweaks::ALL.iter().zip(now) {
                        if let Some(on) = n {
                            v.retain(|x| x != t.id);
                            if *on {
                                v.push(t.id.to_string());
                            }
                        }
                    }
                }
                v
            }
            _ => Vec::new(),
        }
    }

    fn active_preset(&self) -> Option<u8> {
        let mut now = self
            .plan
            .windows
            .clone()
            .unwrap_or_else(crate::options::defaults);
        now.sort();
        let max = if self.wizard_backup { 3 } else { 2 };
        (0..3u8).filter(|i| *i < max || *i == 2).find(|i| {
            if *i == 1 && !self.wizard_backup {
                return false;
            }
            let mut v = self.preset_ids(*i);
            v.sort();
            v == now
        })
    }

    /// The pages of the wizard.
    fn wizard_page(&mut self, page: Page, window: &mut Window, cx: &mut Context<Self>) -> Div {
        use crate::catalog::{self, Group};
        let p = self.p;
        // a new plan: the drivers and the software of the maker found on this PC are ticked once the hardware is known
        // (until then the tick looks again)
        if self.plan_fresh
            && let Some(h) = crate::hardware::ready()
        {
            for id in h.suggested() {
                self.plan.set(id, true);
            }
            self.plan_fresh = false;
        }
        // before a backup: how the single settings of Windows are on this PC (read once)
        if page == Page::Windows && self.wizard_backup && self.this_pc.is_none() {
            self.this_pc = Some(crate::tweaks::ALL.iter().map(|t| (t.now)()).collect());
        }
        let intro = |s: &str| text(s.to_string(), 13.0, p.text2).pb(px(10.0));
        let mut out = div().flex().flex_col().gap(px(6.0));
        match page {
            Page::Hardware => {
                let hw = crate::hardware::ready();
                out = match hw {
                    Some(h) => {
                        let summary = if h.summary.is_empty() {
                            "This PC".to_string()
                        } else {
                            format!("This PC: {}", h.summary)
                        };
                        out.child(
                            card(&p).child(
                                row(36.0)
                                    .child(Self::icon_tile(&p, glyph::PC, 32.0))
                                    .child(text(summary, 13.0, p.text).flex_1().min_w_0()),
                            ),
                        )
                    }
                    None => out.child(
                        row(24.0)
                            .child(ui::spinner(&p, 14.0))
                            .child(text("Detecting the hardware of this PC…", 13.0, p.text2)),
                    ),
                };
                out = out.child(div().h(px(4.0))).child(section(&p, "Drivers"));
                let suggested = hw.map(|h| h.suggested()).unwrap_or_default();
                for item in catalog::of(Group::Driver) {
                    let tags: Vec<(String, Color32)> = if suggested.contains(&item.id) {
                        vec![("Found on this PC".into(), p.accent_text)]
                    } else {
                        Vec::new()
                    };
                    let on = self.plan.has(item.id);
                    out = out.child(Self::choice_card(
                        SharedString::from(format!("drv-{}", item.id)),
                        &p,
                        Some(glyph::DRIVER),
                        item.name,
                        item.line,
                        &tags,
                        on,
                        Self::on(cx, Action::Pick(item.id, !on)),
                    ));
                }
                // the software of the maker of this laptop / PC / motherboard (and what was chosen before)
                let tools = hw.map(|h| h.maker_tools()).unwrap_or_default();
                let shown: Vec<_> = catalog::of(Group::Maker)
                    .filter(|i| tools.contains(&i.id) || self.plan.has(i.id))
                    .collect();
                if !shown.is_empty() {
                    let laptop = hw.is_some_and(|h| h.laptop);
                    out = out.child(div().h(px(8.0))).child(section(
                        &p,
                        if laptop {
                            "Software from the maker of this laptop"
                        } else {
                            "Software from the PC maker"
                        },
                    ));
                    for item in shown {
                        let tags: Vec<(String, Color32)> = if tools.contains(&item.id) {
                            vec![("For this PC".into(), p.accent_text)]
                        } else {
                            Vec::new()
                        };
                        let on = self.plan.has(item.id);
                        out = out.child(Self::choice_card(
                            SharedString::from(format!("maker-{}", item.id)),
                            &p,
                            Some(glyph::PC),
                            item.name,
                            item.line,
                            &tags,
                            on,
                            Self::on(cx, Action::Pick(item.id, !on)),
                        ));
                    }
                }
            }
            Page::Browser => {
                out = out.child(intro(
                    "Microsoft Edge stays in Windows either way. Choose one more browser, or none.",
                ));
                let none = self.plan.browser().is_none();
                static EDGE: catalog::Item = catalog::Item {
                    id: "",
                    name: "Only Microsoft Edge",
                    line: "No other browser",
                    group: Group::Browser,
                    kind: catalog::Kind::Other,
                    source: catalog::Source::Own,
                    license: "",
                };
                let all: Vec<&catalog::Item> = std::iter::once(&EDGE)
                    .chain(catalog::of(Group::Browser))
                    .collect();
                out = out.child(two_columns(all.into_iter().map(|item| {
                    let on = if item.id.is_empty() {
                        none
                    } else {
                        self.plan.has(item.id)
                    };
                    let choice = if item.id.is_empty() || on {
                        None
                    } else {
                        Some(item.id)
                    };
                    Self::choice_card(
                        SharedString::from(format!("browser-{}", item.id)),
                        &p,
                        Some(glyph::GLOBE),
                        item.name,
                        item.line,
                        &[],
                        on,
                        Self::on(cx, Action::Browser(choice)),
                    )
                    .into_any_element()
                })));
            }
            Page::Apps => {
                let chosen = self
                    .plan
                    .apps
                    .iter()
                    .filter_map(|id| catalog::find(id))
                    .filter(|i| matches!(i.group, Group::App | Group::Hemi))
                    .count();
                let search = self.search.clone();
                let field = self.field("search", &search, "Search the programs…", false, true, window, cx);
                out = out
                    .child(
                        row(24.0)
                            .child(
                                text("The newest versions, installed quietly through winget.", 13.0, p.text2)
                                    .flex_1()
                                    .min_w_0(),
                            )
                            .child(ui::semibold(
                                format!("Chosen: {chosen}"),
                                13.0,
                                if chosen > 0 { p.accent_text } else { p.text3 },
                            )),
                    )
                    .child(
                        row(36.0)
                            .child(ui::glyph_el(glyph::SEARCH, 14.0, p.text2))
                            .child(field.flex_1()),
                    )
                    .child(div().h(px(4.0)));
                let q = self.search.trim().to_lowercase();
                let fits = |i: &catalog::Item| {
                    q.is_empty()
                        || i.name.to_lowercase().contains(&q)
                        || i.line.to_lowercase().contains(&q)
                };
                let mut any = false;
                for (kind, title) in catalog::KINDS {
                    let items: Vec<&'static catalog::Item> =
                        catalog::of_kind(*kind).filter(|i| fits(i)).collect();
                    if items.is_empty() {
                        continue;
                    }
                    any = true;
                    let on = catalog::of_kind(*kind)
                        .filter(|i| self.plan.has(i.id))
                        .count();
                    let g = catalog::kind_glyph(*kind);
                    let (head, open) = self.fold_head(
                        Some(g),
                        title,
                        on,
                        catalog::of_kind(*kind).count(),
                        !q.is_empty(),
                        cx,
                    );
                    out = out.child(head);
                    if open {
                        let note = catalog::kind_note(*kind);
                        if !note.is_empty() {
                            out = out.child(text(note, 12.0, p.text3));
                        }
                        out = out.child(self.pick_grid(&items, Some(g), cx));
                    }
                    out = out.child(div().h(px(4.0)));
                }
                let hemi: Vec<&'static catalog::Item> =
                    catalog::of(Group::Hemi).filter(|i| fits(i)).collect();
                if !hemi.is_empty() {
                    any = true;
                    let on = hemi.iter().filter(|i| self.plan.has(i.id)).count();
                    let (head, open) =
                        self.fold_head(Some(glyph::HEMI), "HeMi apps", on, hemi.len(), !q.is_empty(), cx);
                    out = out.child(head);
                    if open {
                        for item in hemi {
                            let on = self.plan.has(item.id);
                            out = out.child(Self::choice_card(
                                SharedString::from(format!("hemi-{}", item.id)),
                                &p,
                                Some(glyph::HEMI),
                                item.name,
                                item.line,
                                &[],
                                on,
                                Self::on(cx, Action::Pick(item.id, !on)),
                            ));
                        }
                    }
                }
                if !any {
                    out = out.child(card(&p).child(row(32.0).child(text(
                        format!("No program fits “{}”.", self.search.trim()),
                        13.0,
                        p.text2,
                    ))));
                }
            }
            Page::Windows => out = out.child(self.windows_page(cx)),
            Page::Settings => {
                out = out
                    .child(intro(
                        "What the new PC gets from this one. Everything is put back in its place after the reinstall.",
                    ))
                    .child(self.backup_page(window, cx));
            }
            Page::Folders => {
                out = out.child(intro(
                    "Your own folders to copy into the backup – they are put back in the same place on the new PC. Profile folders (Documents, Pictures…) go into the new user's profile.",
                ));
                for (i, f) in self.plan.folders.iter().enumerate() {
                    out = out.child(
                        card(&p).child(
                            row(32.0)
                                .child(Self::icon_tile(&p, glyph::FOLDER, 28.0))
                                .child(ui::line(crate::plan::show_folder(f), 14.0, p.text).flex_1())
                                .child(
                                    Btn::new(("remove-folder", i), "")
                                        .icon(glyph::CLOSE)
                                        .subtle()
                                        .tip("Remove")
                                        .render(&p, Self::on(cx, Action::RemoveFolder(i))),
                                ),
                        ),
                    );
                }
                if self.plan.folders.is_empty() {
                    out = out.child(card(&p).child(
                        row(32.0).child(text("No folders – nothing extra is copied.", 13.0, p.text2)),
                    ));
                }
                out = out.child(div().h(px(4.0))).child(
                    row(32.0).child(
                        Btn::new("add-folder", "Add a folder…")
                            .icon(glyph::FOLDER)
                            .render(&p, Self::on(cx, Action::AddFolder)),
                    ),
                );
            }
            Page::Save => out = out.child(self.save_page(window, cx)),
        }
        out
    }

    /// The page "What changes in Windows": a starting point (recommended, like this PC, nothing), then the groups
    /// of single changes to fine-tune.
    fn windows_page(&self, cx: &mut Context<Self>) -> Div {
        let p = self.p;
        let active = self.active_preset();
        let presets: Vec<(u8, &str, char, &str)> = [
            (0u8, "Recommended", glyph::LIKE, "What most people want: cleanup, privacy and updates on – the look of Windows stays as it comes."),
            (1, "Like this PC", glyph::PC, "Every setting Windows lets HeMiMizer read is set as it is on this PC now – the new Windows looks and behaves the same."),
            (2, "Change nothing", glyph::CLOSE, "Windows stays as it comes – HeMiMizer only installs."),
        ]
        .into_iter()
        .filter(|(i, ..)| *i != 1 || self.wizard_backup)
        .collect();
        let mut cards = div().w_full().flex().flex_row().gap(px(8.0));
        for (i, name, g, _) in &presets {
            let on = active == Some(*i);
            cards = cards.child(
                div()
                    .id(("preset", *i as usize))
                    .flex_1()
                    .min_w_0()
                    .bg(if on {
                        theme::mix(p.card, p.accent, 0.14)
                    } else {
                        p.card
                    })
                    .border(px(if on { 1.5 } else { 1.0 }))
                    .border_color(if on { p.accent } else { p.card_stroke })
                    .rounded(px(ui::CARD_RADIUS))
                    .px(px(12.0))
                    .py(px(10.0))
                    .cursor_pointer()
                    .hover(move |s| s.border_color(p.accent))
                    .on_click(Self::on(cx, Action::Preset(*i)))
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap(px(2.0))
                    .child(ui::glyph_el(*g, 20.0, if on { p.accent_text } else { p.text2 }))
                    .child(ui::semibold(name.to_string(), 13.5, p.text).truncate()),
            );
        }
        let explain = match active {
            Some(i) => presets.iter().find(|x| x.0 == i).map(|x| x.3).unwrap_or(""),
            None => "Your own choice – the groups below show what is on.",
        };
        let mut out = div()
            .flex()
            .flex_col()
            .gap(px(6.0))
            .child(text(
                "Each change on its own. Pick a starting point, then open a group to fine-tune it.",
                13.0,
                p.text2,
            ))
            .child(div().h(px(4.0)))
            .child(cards)
            .child(text(explain, 12.0, p.text3))
            .child(div().h(px(6.0)));

        // the groups: the steps that are options, the single settings of tweaks.rs
        enum Row {
            Step(&'static str),
            Tweak(usize),
        }
        let steps = |ids: &[&'static str]| ids.iter().map(|id| Row::Step(id)).collect::<Vec<_>>();
        let plan = &self.plan;
        let tweaks_of = |g: crate::tweaks::Group| {
            crate::tweaks::ALL
                .iter()
                .enumerate()
                .filter(move |(_, t)| t.group == g && crate::tweaks::offered(t.id, plan))
                .map(|(i, _)| Row::Tweak(i))
        };
        let mut groups: Vec<(&str, char, Vec<Row>)> = vec![(
            "Clean up",
            glyph::BROOM,
            steps(&[
                "restore-point",
                "microsoft-apps",
                "ad-software",
                "xbox-apps",
                "hibernation",
                "cleanup",
            ]),
        )];
        for (g, title, icon) in crate::tweaks::GROUPS {
            let mut rows: Vec<Row> = tweaks_of(*g).collect();
            if *g == crate::tweaks::Group::System {
                rows.push(Row::Step("startup"));
            }
            groups.push((title, *icon, rows));
        }
        groups.push((
            "Updates and runtimes",
            glyph::SYNC,
            steps(&[
                "windows-update",
                "store",
                "runtimes",
                "no-wu-drivers",
                "features",
            ]),
        ));
        for (title, icon, rows) in groups {
            let id_of = |r: &Row| match r {
                Row::Step(id) => *id,
                Row::Tweak(i) => crate::tweaks::ALL[*i].id,
            };
            let on = rows
                .iter()
                .filter(|r| self.plan.windows_on(id_of(r)))
                .count();
            let (head, open) = self.fold_head(Some(icon), title, on, rows.len(), false, cx);
            out = out.child(head);
            if open {
                for r in &rows {
                    let id = id_of(r);
                    let (name, detail, tags) = match r {
                        Row::Step(id) => {
                            let Some(s) = self.steps.iter().find(|s| s.id == *id) else {
                                continue;
                            };
                            (s.title.0, self.option_detail(id, s.detail.0), Vec::new())
                        }
                        Row::Tweak(i) => {
                            let t = &crate::tweaks::ALL[*i];
                            (t.title, t.detail.to_string(), self.tweak_tags(*i, t.id))
                        }
                    };
                    let on = self.plan.windows_on(id);
                    out = out.child(Self::choice_card(
                        SharedString::from(format!("win-{id}")),
                        &p,
                        None,
                        name,
                        &detail,
                        &tags,
                        on,
                        Self::on(cx, Action::WinOpt(id, !on)),
                    ));
                }
                out = out.child(div().h(px(2.0)));
            }
            out = out.child(div().h(px(2.0)));
        }
        out
    }

    /// Shown in the part "Take along" only when the program it belongs to was chosen: (part of config.rs, catalog id).
    const PROGRAM_PARTS: &'static [(&'static str, &'static str)] = &[
        ("vlc", "vlc"),
        ("qbittorrent", "qbittorrent"),
        ("brave", "brave"),
        ("steam", "steam"),
        ("amd", "amd-gpu"),
        ("oc", "amd-gpu"),
    ];

    /// The item of the backup is offered: the settings of a program only when it was chosen; the installers and the
    /// own folders have pages of their own; HeMiDock is not installed by the public HeMiMizer.
    fn backup_visible(&self, id: &str) -> bool {
        if id == crate::backup::INSTALLERS || id == crate::backup::FOLDERS || id == "hemidock" {
            return false;
        }
        if id == "wifi" {
            return self.has_wifi;
        }
        if let Some((_, app)) = Self::PROGRAM_PARTS.iter().find(|(part, _)| *part == id) {
            return self.plan.has(app);
        }
        if let Some(d) = crate::appdata::find(id) {
            return if d.found_only() {
                self.found_apps.contains(&id)
            } else {
                self.plan.has(id)
            };
        }
        true
    }

    fn is_program_part(id: &str) -> bool {
        Self::PROGRAM_PARTS.iter().any(|(part, _)| *part == id)
            || crate::appdata::find(id).is_some()
    }

    /// A line under a part of the backup.
    fn part_detail(id: &str) -> &'static str {
        match id {
            "wallpaper" => "On the desktop and the lock screen",
            "pins" => "Start and the taskbar",
            "defender" => "The protection settings and exclusions",
            "appearance" => "Dark mode and the accent color",
            "explorer" => "File extensions, hidden files and the view",
            "mouse" => "Pointer speed, scrolling and double-click speed",
            "wifi" => {
                "The saved networks with their passwords – only into a backup with a password"
            }
            "fonts" => "Fonts you installed – for Adobe, DaVinci Resolve, Office…",
            "scaling" => "The size of text and apps, per monitor",
            "steam" => "Where your games are (Defender leaves them out)",
            "vlc" => "Settings and skin",
            "qbittorrent" => "Settings and layout",
            "brave" => "Look, settings and extensions – no history or passwords",
            "amd" => "3D settings and Adrenalin",
            "oc" => "The tuning profile exported in Adrenalin",
            _ => "",
        }
    }

    fn backup_glyph(id: &str) -> char {
        match id {
            "wallpaper" => glyph::PICTURE,
            "pins" => glyph::PIN,
            "defender" => glyph::SHIELD,
            "appearance" => glyph::COLOR,
            "explorer" => glyph::FOLDER,
            "mouse" => glyph::MOUSE,
            "scaling" => glyph::MONITOR,
            "drives" => glyph::DRIVE,
            "wifi" => glyph::GLOBE,
            "fonts" => glyph::COLOR,
            _ => crate::catalog::find(id)
                .map(|i| crate::catalog::kind_glyph(i.kind))
                .unwrap_or(glyph::SETTINGS),
        }
    }

    /// The state of one thing in a running list: done, failed, running or waiting.
    fn state_mark(p: &Palette, state: Option<&Result<String, String>>, running: bool) -> AnyElement {
        match state {
            Some(Ok(_)) => ui::glyph_el(glyph::COMPLETED, 16.0, p.success).into_any_element(),
            Some(Err(_)) => ui::glyph_el(glyph::ERROR, 16.0, p.critical).into_any_element(),
            None if running => div().child(ui::spinner(p, 16.0)).into_any_element(),
            None => div().w(px(16.0)).into_any_element(),
        }
    }

    /// What the backup takes – before it: Windows and the programs chosen, with switches; while it runs: its state.
    fn backup_page(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> Div {
        let p = self.p;
        let running = matches!(self.phase, Phase::BackingUp | Phase::BackedUp);
        let mut out = div().flex().flex_col().gap(px(6.0));
        if running {
            out = out.child(section(&p, tr("What is backed up", "Co se zálohuje")));
            for (i, item) in self.backup_items.iter().enumerate() {
                if !self.backup_on[i] {
                    continue;
                }
                let state = &self.backup_done[i];
                let now = self.backup_now == Some(i);
                let detail = match state {
                    Some(Ok(t)) | Some(Err(t)) => t.lines().next().unwrap_or("").to_string(),
                    None if now => self.backup_log.clone(),
                    None => String::new(),
                };
                let color = if matches!(state, Some(Err(_))) {
                    p.critical
                } else {
                    p.text2
                };
                out = out.child(
                    card(&p).child(
                        row(36.0)
                            .child(Self::state_mark(&p, state.as_ref(), now))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .flex()
                                    .flex_col()
                                    .gap(px(1.0))
                                    .child(text(item.name, 14.0, p.text))
                                    .when(!detail.is_empty(), |d| d.child(text(detail, 12.0, color))),
                            )
                            // the OC profile cannot be read from Adrenalin: the file exported there is chosen here
                            .when(item.id == "oc" && matches!(state, Some(Err(_))), |d| {
                                d.child(
                                    Btn::new(("pick-oc", i), "")
                                        .icon(glyph::OPEN_FILE)
                                        .subtle()
                                        .tip("Choose the exported profile (.xml)")
                                        .render(&p, Self::on(cx, Action::PickOc(i))),
                                )
                            }),
                    ),
                );
            }
            let where_ = format!(
                "{} {}",
                tr("Into", "Do"),
                config::dir()
                    .parent()
                    .map(|d| d.display().to_string())
                    .unwrap_or_default()
            );
            out = out.child(text(where_, 12.0, p.text3));
            if let Some(r) = &self.sealed {
                out = out.child(div().h(px(4.0))).child(match r {
                    Ok(t) => info_bar(&p, Tone::Success, &format!("Protected with the password: {t}"), None),
                    Err(e) => info_bar(
                        &p,
                        Tone::Critical,
                        &format!("Not encrypted – the backup is NOT protected: {e}"),
                        None,
                    ),
                });
            }
            // at the end: one .zip is easier to move than the folder – asked, not done by itself
            if self.phase == Phase::BackedUp {
                let state = self.pack.lock().unwrap().clone();
                let (title, line, color) = match &state {
                    None => ("Pack it into one .zip?", "One file is easier to copy to another drive. HeMiMizer unpacks it by itself when the .zip is next to HeMiMizer.exe.".to_string(), p.text2),
                    Some(None) => ("Packing…", String::new(), p.text2),
                    Some(Some(Ok(t))) => ("Packed", t.clone(), p.text2),
                    Some(Some(Err(e))) => ("Not packed", e.clone(), p.critical),
                };
                let end: Option<AnyElement> = match &state {
                    Some(None) => Some(div().child(ui::spinner(&p, 16.0)).into_any_element()),
                    Some(Some(Ok(_))) => None,
                    _ => Some(
                        Btn::new("pack", "Pack into .zip")
                            .render(&p, Self::on(cx, Action::Pack))
                            .into_any_element(),
                    ),
                };
                out = out.child(div().h(px(8.0))).child(
                    card(&p).child(
                        row(36.0)
                            .child(Self::icon_tile(&p, glyph::SAVE, 32.0))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .flex()
                                    .flex_col()
                                    .gap(px(1.0))
                                    .child(text(title, 14.0, p.text))
                                    .when(!line.is_empty(), |d| d.child(text(line, 12.0, color))),
                            )
                            .when_some(end, |d, e| d.child(e)),
                    ),
                );
            }
            return out;
        }
        let item_card = |this: &Self, i: usize, cx: &mut Context<Self>| {
            let item = &this.backup_items[i];
            let mut tags: Vec<(String, Color32)> = Vec::new();
            let detail = if item.id == "drives" {
                if this.found_drives.is_empty() {
                    "No network drives are mapped on this PC".to_string()
                } else {
                    let letters: Vec<String> = this
                        .found_drives
                        .iter()
                        .map(|(l, _)| format!("{l}:"))
                        .collect();
                    format!(
                        "All drives mapped on this PC ({}) – the passwords are asked on the new PC",
                        letters.join(", ")
                    )
                }
            } else if let Some(d) = crate::appdata::find(item.id) {
                if d.found_only() {
                    tags.push(("Found on this PC".into(), p.accent_text));
                } else if !crate::appdata::present(item.id) {
                    tags.push(("Not on this PC".into(), p.text3));
                }
                d.what.to_string()
            } else {
                Self::part_detail(item.id).to_string()
            };
            Self::choice_card(
                SharedString::from(format!("take-{}", item.id)),
                &p,
                Some(Self::backup_glyph(item.id)),
                item.name,
                &detail,
                &tags,
                this.backup_on[i],
                Self::on(cx, Action::ToggleBackup(i)),
            )
        };
        let windows: Vec<usize> = (0..self.backup_items.len())
            .filter(|&i| {
                self.backup_visible(self.backup_items[i].id)
                    && !Self::is_program_part(self.backup_items[i].id)
            })
            .collect();
        let programs: Vec<usize> = (0..self.backup_items.len())
            .filter(|&i| {
                self.backup_visible(self.backup_items[i].id)
                    && Self::is_program_part(self.backup_items[i].id)
            })
            .collect();
        let on = |v: &[usize]| v.iter().filter(|&&i| self.backup_on[i]).count();
        let (head, open) = self.fold_head(
            Some(glyph::WINDOWS),
            "Windows",
            on(&windows),
            windows.len(),
            false,
            cx,
        );
        out = out.child(head);
        if open {
            for i in &windows {
                out = out.child(item_card(self, *i, cx));
            }
        }
        out = out.child(div().h(px(4.0)));
        let (head, open) = self.fold_head(
            Some(glyph::APPS),
            "Your programs",
            on(&programs),
            programs.len(),
            false,
            cx,
        );
        out = out.child(head);
        if open {
            if programs.is_empty() {
                out = out.child(card(&p).child(text(
                    "None of the programs you chose keeps settings HeMiMizer can take along – browsers, chat and game launchers bring them back when you sign in.",
                    13.0,
                    p.text2,
                )));
            }
            for i in &programs {
                out = out.child(item_card(self, *i, cx));
            }
            // the programs chosen whose settings stay in their account
            let rest = crate::appdata::not_covered(&self.plan.apps);
            if !rest.is_empty() && !programs.is_empty() {
                out = out.child(text(
                    format!(
                        "{} – their settings come back when you sign in, or they have none to take along.",
                        rest.join(", ")
                    ),
                    12.0,
                    p.text3,
                ));
            }
        }
        out
    }

    /// A tile of the summary: an icon, a big number, what it counts.
    fn tile(p: &Palette, g: char, n: usize, label: &str) -> Div {
        div()
            .flex_1()
            .min_w_0()
            .bg(p.card)
            .border_1()
            .border_color(p.card_stroke)
            .rounded(px(ui::CARD_RADIUS))
            .px(px(12.0))
            .py(px(10.0))
            .flex()
            .flex_row()
            .items_center()
            .gap(px(10.0))
            .child(Self::icon_tile(p, g, 30.0))
            .child(
                div()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .font_family(theme::fonts().display)
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_size(px(22.0))
                            .text_color(p.text)
                            .child(n.to_string()),
                    )
                    .child(ui::line(label.to_string(), 12.0, p.text2)),
            )
    }

    /// The last page: a summary, where the backup goes (before a backup), the name of the PC, the list to install.
    fn save_page(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Div {
        use crate::catalog::{self, Group};
        let p = self.p;
        let items: Vec<&'static catalog::Item> = self
            .plan
            .apps
            .iter()
            .filter_map(|id| catalog::find(id))
            .collect();
        let drivers = items
            .iter()
            .filter(|i| matches!(i.group, Group::Driver | Group::Maker))
            .count();
        let programs = items.len() - drivers;
        let effective = self
            .plan
            .windows
            .clone()
            .unwrap_or_else(crate::options::defaults);
        let changes = effective
            .iter()
            .filter(|id| crate::options::is_option(id) || crate::tweaks::find(id).is_some())
            .count();
        let along = (0..self.backup_items.len())
            .filter(|&i| self.backup_on[i] && self.backup_visible(self.backup_items[i].id))
            .count();
        let mut tiles: Vec<(char, usize, &str)> = vec![
            (glyph::DRIVER, drivers, "Drivers and tools"),
            (glyph::APPS, programs, "Programs"),
            (glyph::WINDOWS, changes, "Changes in Windows"),
        ];
        if self.wizard_backup {
            tiles.push((
                glyph::SAVE,
                along + usize::from(!self.plan.folders.is_empty()),
                "Taken along",
            ));
        }
        let mut tile_row = div().w_full().flex().flex_row().gap(px(8.0));
        for (g, n, label) in &tiles {
            tile_row = tile_row.child(Self::tile(&p, *g, *n, label));
        }
        let mut out = div().flex().flex_col().gap(px(6.0)).child(tile_row).child(div().h(px(8.0)));
        let note = |s: &str, c: Color32| text(s.to_string(), 12.0, c);
        if self.wizard_backup {
            let save_to = self.save_to.clone();
            let path = self.path_row("save_to", &save_to, "Folder", Action::BrowseSaveTo, window, cx);
            let pw = self.field("seal_pw", "", "Password", true, true, window, cx);
            let pw2 = self.field("seal_pw2", "", "The same once more", true, true, window, cx);
            out = out
                .child(section(&p, "Save to"))
                .child(
                    card(&p).child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(6.0))
                            .child(note("The backup and HeMiMizer itself go into this folder – a USB stick or a network drive is best. Start HeMiMizer from there after reinstalling.", p.text2))
                            .child(path),
                    ),
                )
                .child(div().h(px(8.0)))
                .child(section(&p, "Installers"))
                .child(Self::choice_card(
                    "offline",
                    &p,
                    Some(glyph::DOWNLOAD),
                    "Download all installers now",
                    "The new PC then installs everything without the internet (needs more space)",
                    &[],
                    self.plan.offline,
                    Self::on(cx, Action::Offline(!self.plan.offline)),
                ))
                .child(div().h(px(8.0)))
                .child(section(&p, "Password"))
                .child(
                    card(&p).child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(6.0))
                            .child(note("Encrypts your settings, Wi-Fi passwords, program settings and your folders (AES-256). HeMiMizer asks for it on the new PC. Empty: not protected.", p.text2))
                            .child(pw)
                            .child(pw2),
                    ),
                );
            if self.seal_pw != self.seal_pw2 && !self.seal_pw2.is_empty() {
                out = out.child(note("The two passwords are not the same.", p.critical));
            } else if self.wifi_on() && self.seal_pw.is_empty() {
                out = out.child(note("The Wi-Fi passwords go only into a protected backup – set a password, or leave out Wi-Fi networks on the Take along page.", p.caution));
            } else if self.logins_on() && self.seal_pw.is_empty() {
                out = out.child(note("Without a password the backup is readable by anyone who has it – it contains saved logins (network drives, FileZilla, WinSCP, PuTTY, Thunderbird or Git).", p.caution));
            } else if !self.seal_pw.is_empty() {
                out = out.child(note("Keep the password safe – without it the backup cannot be opened.", p.text3));
            }
            out = out.child(div().h(px(8.0)));
        }
        let pc_name = self.plan.pc_name.clone();
        let name_field = self.field("pc_name", &pc_name, "e.g. HOME-PC", false, true, window, cx);
        out = out.child(section(&p, "PC name")).child(
            card(&p).child(
                row(36.0)
                    .child(two_lines(
                        &p,
                        "New name",
                        "Empty: Windows keeps its name. Letters, digits and hyphens, at most 15.",
                    ))
                    .child(name_field.w(px(200.0)).flex_none()),
            ),
        );
        if !crate::plan::valid_pc_name(&self.plan.pc_name) {
            out = out.child(note("This name cannot be used.", p.critical));
        }
        out = out.child(div().h(px(8.0))).child(section(&p, "To install"));
        if items.is_empty() {
            out = out.child(card(&p).child(text("Nothing – only Windows settings.", 13.0, p.text2)));
        } else {
            out = out.child(div().w_full().flex().flex_row().flex_wrap().gap(px(6.0)).children(
                items.iter().map(|i| {
                    div()
                        .bg(p.card)
                        .border_1()
                        .border_color(p.card_stroke)
                        .rounded(px(12.0))
                        .px(px(10.0))
                        .py(px(4.0))
                        .child(text(i.name, 12.5, p.text))
                }),
            ));
        }
        if !self.plan.licensed().is_empty() {
            let names: Vec<&str> = self.plan.licensed().iter().map(|i| i.name).collect();
            out = out.child(div().h(px(2.0))).child(note(
                &format!(
                    "The license terms of {} are shown during setup, before they are installed.",
                    names.join(", ")
                ),
                p.text3,
            ));
        }
        // where each new program goes: only what is ticked here is done
        let progs = crate::shortcuts::programs(&self.plan);
        if !progs.is_empty() {
            let cell = |d: Div| d.w(px(86.0)).flex_none().flex().justify_center();
            let mut grid = div().flex().flex_col().gap(px(8.0)).child(
                row(20.0)
                    .gap(px(0.0))
                    .child(note("Program", p.text2).flex_1())
                    .children(["Desktop", "Start", "Taskbar", "With Windows"].map(|h| cell(div()).child(note(h, p.text2)))),
            );
            for item in &progs {
                let plan = &self.plan;
                let mut line = row(24.0).gap(px(0.0)).child(ui::line(item.name, 13.0, p.text).flex_1());
                for (k, list) in [&plan.desktop, &plan.start_pins, &plan.taskbar].into_iter().enumerate() {
                    let on = crate::plan::in_list(list, item.id);
                    line = line.child(cell(div()).child(Self::check(
                        (SharedString::from(format!("sc-{}", item.id)), k),
                        &p,
                        on,
                        Self::on(cx, Action::Shortcut(k as u8, item.id, !on)),
                    )));
                }
                if crate::shortcuts::can_start(item.id) {
                    let on = crate::plan::in_list(&plan.startup, item.id);
                    line = line.child(cell(div()).child(Self::check(
                        (SharedString::from(format!("sc-{}", item.id)), 3),
                        &p,
                        on,
                        Self::on(cx, Action::Shortcut(3, item.id, !on)),
                    )));
                } else {
                    line = line.child(
                        cell(div()).child(
                            div()
                                .id(SharedString::from(format!("no-start-{}", item.id)))
                                .child(text("–", 13.0, p.text3))
                                .tooltip(|window, cx| {
                                    Tooltip::new("It does not start with Windows by itself").build(window, cx)
                                }),
                        ),
                    );
                }
                grid = grid.child(line);
            }
            out = out
                .child(div().h(px(8.0)))
                .child(section(&p, "Shortcuts and startup"))
                .child(note("Where the new programs go. Desktop not ticked: the shortcut its installer puts there is removed. Start with Windows not ticked: it does not start by itself.", p.text2))
                .child(card(&p).child(grid));
        }
        out
    }

    /// A small tick box.
    fn check(
        id: impl Into<ElementId>,
        p: &Palette,
        on: bool,
        click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Stateful<Div> {
        let p = *p;
        div()
            .id(id)
            .flex_none()
            .size(px(20.0))
            .rounded(px(4.0))
            .cursor_pointer()
            .flex()
            .items_center()
            .justify_center()
            .when(on, |d| d.bg(p.accent).child(ui::glyph_el(glyph::CHECK, 12.0, p.on_accent)))
            .when(!on, |d| {
                d.bg(p.card)
                    .border_1()
                    .border_color(p.text3)
                    .hover(move |s| s.border_color(p.text2))
            })
            .on_click(click)
    }

    /// Before the run: the license terms of the programs, the installers of the drivers, the password of the NAS, Run.
    fn start_page(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let p = self.p;
        let (tone, msg) = if self.offline > 0 {
            (
                Tone::Success,
                tr(
                    "Installers from the backup: {n} – programs are installed offline.",
                    "Instalační programy ze zálohy: {n} – programy se nainstalují offline.",
                )
                .replace("{n}", &self.offline.to_string()),
            )
        } else {
            (Tone::Caution, tr("No installers from a backup – the programs are downloaded after the internet is connected.", "Žádné instalační programy ze zálohy – programy se stáhnou po připojení k internetu.").to_string())
        };
        let mut out = div()
            .flex()
            .flex_col()
            .gap(px(6.0))
            .child(info_bar(&p, tone, &msg, None))
            .child(div().h(px(4.0)));
        // the overview: what the run will do, step by step (nothing else is done)
        if self
            .overview
            .as_ref()
            .is_none_or(|(plan, _)| *plan != self.plan)
        {
            let todo = self
                .chosen
                .iter()
                .copied()
                .filter(|&i| steps::applies(self.steps[i].id))
                .collect();
            self.overview = Some((self.plan.clone(), todo));
        }
        let todo = self
            .overview
            .as_ref()
            .map(|(_, t)| t.clone())
            .unwrap_or_default();
        let (head, open) = self.fold_head(
            Some(glyph::INFO),
            "What HeMiMizer will do",
            todo.len(),
            todo.len(),
            false,
            cx,
        );
        out = out.child(head);
        if open {
            let mut list = div().flex().flex_col().gap(px(3.0));
            for (n, &i) in todo.iter().enumerate() {
                let s = &self.steps[i];
                list = list.child(
                    div()
                        .flex()
                        .flex_row()
                        .items_start()
                        .child(text(format!("{}.", n + 1), 12.5, p.text3).w(px(22.0)).flex_none())
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .flex()
                                .flex_col()
                                .child(text(s.title(), 13.0, p.text))
                                .child(text(tr(s.detail.0, s.detail.1), 11.5, p.text2)),
                        ),
                );
            }
            out = out.child(card(&p).child(list)).child(div().h(px(4.0)));
        }
        let licensed = self.plan.licensed();
        if !licensed.is_empty() {
            out = out
                .child(section(&p, "License terms"))
                .child(text("These programs have their own license terms. HeMiMizer installs them only when you accept them – or leave them out.", 12.0, p.text2));
            for (k, item) in licensed.iter().enumerate() {
                out = out.child(
                    card(&p).child(
                        row(30.0)
                            .child(text(item.name, 14.0, p.text).flex_1())
                            .child(
                                Btn::new(("license", k), "License terms")
                                    .icon(glyph::OPEN_LINK)
                                    .subtle()
                                    .render(&p, Self::on(cx, Action::Open(item.license.to_string()))),
                            ),
                    ),
                );
            }
            out = out.child(Self::choice_card(
                "accept",
                &p,
                None,
                "I accept the license terms of all programs above",
                "Needed to install them",
                &[],
                self.plan.accepted,
                Self::on(cx, Action::Accept(!self.plan.accepted)),
            ));
            if !self.plan.accepted {
                out = out.child(
                    row(32.0).child(
                        Btn::new("leave-out", "Leave them out").render(&p, Self::on(cx, Action::DropLicensed)),
                    ),
                );
            }
            out = out.child(div().h(px(8.0)));
        }
        if self.plan.has("amd-chipset")
            || self.plan.has("amd-gpu")
            || !self.driver_paths.iter().all(|d| d.is_empty())
        {
            out = out.child(section(
                &p,
                tr(
                    "AMD drivers (offline, right after the network drives)",
                    "Ovladače AMD (offline, hned po síťových discích)",
                ),
            ));
            let labels = [
                tr("AMD chipset driver", "Ovladač čipsetu AMD"),
                tr(
                    "AMD graphics driver (Adrenalin)",
                    "Ovladač grafiky AMD (Adrenalin)",
                ),
            ];
            for (i, label) in labels.iter().enumerate() {
                let value = self.driver_paths[i].clone();
                let path = self.path_row(
                    &format!("drv{i}"),
                    &value,
                    tr("Empty = skipped", "Prázdné = přeskočit"),
                    Action::BrowseDriver(i),
                    window,
                    cx,
                );
                out = out.child(
                    card(&p).child(
                        div()
                            .py(px(4.0))
                            .flex()
                            .flex_col()
                            .gap(px(8.0))
                            .child(ui::semibold(*label, 14.0, p.text))
                            .child(path),
                    ),
                );
            }
            out = out.child(div().h(px(8.0)));
        }
        if !self.passwords.is_empty() {
            out = out.child(section(
                &p,
                tr("Password for the network drives", "Heslo k síťovým diskům"),
            ));
            for i in 0..self.passwords.len() {
                let (server, user) = (self.passwords[i].0.clone(), self.passwords[i].1.clone());
                let saved = programs::saved_user(&server).is_some();
                let hint = if saved {
                    tr(
                        "Saved in Windows – may stay empty",
                        "Uložené ve Windows – může zůstat prázdné",
                    )
                } else {
                    tr("Password", "Heslo")
                };
                let user_field = self.field(&format!("pwuser{i}"), &user, tr("User", "Uživatel"), false, true, window, cx);
                let pw_field = self.field(&format!("pwpass{i}"), "", hint, true, true, window, cx);
                out = out.child(
                    card(&p).child(
                        div()
                            .py(px(4.0))
                            .flex()
                            .flex_col()
                            .gap(px(6.0))
                            .child(ui::semibold(server, 14.0, p.text))
                            .child(user_field)
                            .child(pw_field),
                    ),
                );
            }
            out = out.child(text(
                tr(
                    "Windows saves it in Credential Manager; HeMiMizer does not keep it.",
                    "Windows ho uloží do Správce přihlašovacích údajů; HeMiMizer si ho nenechává.",
                ),
                12.0,
                p.text3,
            ));
        }
        out
    }

    /// Run can start: no license terms to accept, or accepted.
    fn licences_ok(&self) -> bool {
        self.plan.licensed().is_empty() || self.plan.accepted
    }

    /// Downloads that failed: choose the files by hand, try again, or go on.
    fn need_files_page(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Option<Div> {
        let p = self.p;
        let list = self.need_files.clone()?;
        let mut out = div().flex().flex_col().gap(px(6.0)).child(info_bar(
            &p,
            Tone::Caution,
            tr(
                "These installers could not be downloaded.",
                "Tyto instalační programy se nepodařilo stáhnout.",
            ),
            None,
        ));
        for (i, (_, name, err, path)) in list.iter().enumerate() {
            let row_el = self.path_row(
                &format!("need{i}"),
                path,
                tr(
                    "The installer downloaded by hand",
                    "Instalační program stažený ručně",
                ),
                Action::BrowseFile(i),
                window,
                cx,
            );
            out = out.child(
                card(&p).child(
                    div()
                        .py(px(4.0))
                        .flex()
                        .flex_col()
                        .gap(px(4.0))
                        .child(ui::semibold(name.clone(), 14.0, p.text))
                        .child(text(err.clone(), 12.0, p.text2))
                        .child(div().h(px(2.0)))
                        .child(row_el),
                ),
            );
        }
        Some(
            out.child(div().h(px(4.0))).child(
                row(32.0)
                    .child(
                        Btn::new("retry-downloads", tr("Try again", "Zkusit znovu"))
                            .icon(glyph::RESTART)
                            .render(&p, Self::on(cx, Action::RetryDownloads)),
                    )
                    .child(
                        Btn::new(
                            "continue-downloads",
                            tr("Continue (without the empty ones)", "Pokračovat (bez prázdných)"),
                        )
                        .icon(glyph::PLAY)
                        .accent()
                        .render(&p, Self::on(cx, Action::ContinueDownloads)),
                    ),
            ),
        )
    }

    /// During the run: the step, out of how many, what it does; what failed so far.
    fn progress_page(&self) -> Div {
        let p = self.p;
        let total = self.chosen.len().max(1);
        let n = (self.done + 1).min(total);
        let head = tr("Step {i} of {n}", "Krok {i} z {n}")
            .replace("{i}", &n.to_string())
            .replace("{n}", &total.to_string());
        let title = self
            .current
            .map(|c| self.steps[c].title())
            .unwrap_or(tr("Starting…", "Začínám…"));
        let what = if self.log_line.is_empty() {
            self.current
                .map(|c| self.steps[c].detail())
                .unwrap_or("")
                .to_string()
        } else {
            format!("{}…", self.log_line)
        };
        div()
            .flex()
            .flex_col()
            .gap(px(6.0))
            .child(
                card(&p).child(
                    div()
                        .py(px(6.0))
                        .flex()
                        .flex_col()
                        .gap(px(6.0))
                        .child(row(24.0).child(ui::spinner(&p, 18.0)).child(ui::semibold(head, 14.0, p.text2)))
                        .child(
                            div()
                                .font_family(theme::fonts().display)
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_size(px(22.0))
                                .text_color(p.text)
                                .child(title),
                        )
                        .child(text(what, 13.0, p.text2))
                        .child(div().h(px(6.0)))
                        .child(ui::progress(&p, self.done as f32 / total as f32)),
                ),
            )
            .child(self.failure_list())
    }

    fn failure_list(&self) -> Div {
        let p = self.p;
        let mut out = div().flex().flex_col().gap(px(6.0));
        if self.failures.is_empty() {
            return out;
        }
        out = out.child(div().h(px(8.0))).child(section(&p, tr("Failed", "Selhalo")));
        for (title, err) in &self.failures {
            out = out.child(
                card(&p).child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(2.0))
                        .child(
                            row(24.0)
                                .child(ui::glyph_el(glyph::ERROR, 16.0, p.critical))
                                .child(ui::semibold(title.clone(), 14.0, p.text)),
                        )
                        .child(text(err.clone(), 12.0, p.text2)),
                ),
            );
        }
        out
    }

    /// After the run: how it went, what failed, what is left to do by hand.
    fn result_page(&self, cx: &mut Context<Self>) -> Div {
        let p = self.p;
        let total = self.chosen.len();
        let (tone, msg) = if self.restart_at.is_some() {
            (
                Tone::Caution,
                tr(
                    "The drivers are installed – the PC restarts and HeMiMizer continues after you sign in.",
                    "Ovladače jsou nainstalované – PC se restartuje a HeMiMizer po přihlášení pokračuje.",
                )
                .to_string(),
            )
        } else if self.failures.is_empty() {
            (
                Tone::Success,
                tr(
                    "Done – all {n} steps went well.",
                    crate::i18n::plural(
                        total,
                        "Hotovo – krok proběhl v pořádku.",
                        "Hotovo – všechny {n} kroky proběhly v pořádku.",
                        "Hotovo – všech {n} kroků proběhlo v pořádku.",
                    ),
                )
                .replace("{n}", &total.to_string()),
            )
        } else {
            (
                Tone::Caution,
                tr(
                    "Done – {f} of {n} steps failed.",
                    "Hotovo – selhalo kroků: {f} z {n}.",
                )
                .replace("{f}", &self.failures.len().to_string())
                .replace("{n}", &total.to_string()),
            )
        };
        let mut out = div()
            .flex()
            .flex_col()
            .gap(px(6.0))
            .child(info_bar(&p, tone, &msg, None))
            .child(self.failure_list());
        if self.restart_at.is_some() {
            return out;
        }
        let bye = if steps::removes_data() {
            "When you press Done, HeMiMizer removes itself from this PC (HeMiMizer.exe is deleted at the next restart). Note what is left to do below first."
        } else {
            "When you press Done, HeMiMizer removes everything it put on this PC. It stays on its drive with the backup, for the next time."
        };
        out = out
            .child(div().h(px(2.0)))
            .child(text(bye, 12.0, p.text3))
            .child(div().h(px(8.0)))
            .child(section(&p, tr("Left to do by hand", "Zbývá udělat ručně")));
        // the default apps of the programs that were installed
        let apps = crate::catalog::default_apps(&self.plan);
        if !apps.is_empty() {
            out = out.child(
                card(&p).child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(6.0))
                        .child(two_lines(
                            &p,
                            "Default apps",
                            "Windows does not let programs choose them – open each one and click Set default.",
                        ))
                        .child(div().flex().flex_row().flex_wrap().gap(px(6.0)).children(
                            apps.into_iter().enumerate().map(|(k, app)| {
                                Btn::new(("default-app", k), app)
                                    .icon(glyph::OPEN_LINK)
                                    .render(&p, Self::on(cx, Action::DefaultApps(app)))
                            }),
                        )),
                ),
            );
        }
        for n in &self.notes {
            out = out.child(
                card(&p).child(
                    row(44.0)
                        .child(ui::glyph_el(glyph::INFO, 16.0, p.accent_text))
                        .child(text(n.clone(), 13.0, p.text).flex_1().min_w_0()),
                ),
            );
        }
        out
    }

    fn footer(&self, cx: &mut Context<Self>) -> Div {
        let p = self.p;
        let mut out = div().flex().flex_col().gap(px(8.0));
        if self.waiting_internet && self.phase == Phase::Running {
            out = out.child(
                div()
                    .w_full()
                    .bg(p.caution_bg)
                    .border_1()
                    .border_color(p.caution)
                    .rounded(px(8.0))
                    .px(px(14.0))
                    .py(px(10.0))
                    .child(
                        row(40.0)
                            .gap(px(12.0))
                            .child(gpui_kit::component::spinner::Spinner::new().color(p.caution.into()))
                            .child(two_lines(
                                &p,
                                tr("Connect the PC to the internet", "Připoj PC k internetu"),
                                tr("The drivers are installed. HeMiMizer goes on by itself as soon as the PC is online.", "Ovladače jsou nainstalované. HeMiMizer sám pokračuje, jakmile bude PC online."),
                            )),
                    ),
            );
        }
        if let Some(at) = self.restart_at {
            let left = at.saturating_duration_since(Instant::now()).as_secs();
            let t = tr(
                "The PC restarts in {s} s, then HeMiMizer continues.",
                "PC se restartuje za {s} s, pak HeMiMizer pokračuje.",
            )
            .replace("{s}", &left.to_string());
            out = out.child(
                div()
                    .w_full()
                    .bg(p.caution_bg)
                    .border_1()
                    .border_color(p.card_stroke)
                    .rounded(px(8.0))
                    .pl(px(14.0))
                    .pr(px(8.0))
                    .py(px(6.0))
                    .child(
                        row(32.0)
                            .child(ui::glyph_el(glyph::RESTART, 16.0, p.caution))
                            .child(text(t, 13.0, p.text).flex_1().min_w_0())
                            .child(
                                Btn::new("restart-now", tr("Restart now", "Restartovat hned"))
                                    .accent()
                                    .render(&p, Self::on(cx, Action::RestartNow)),
                            )
                            .child(
                                Btn::new("restart-later", tr("Not now", "Teď ne"))
                                    .render(&p, Self::on(cx, Action::CancelRestart)),
                            ),
                    ),
            );
        }
        // the buttons on the right, the main one last (rightmost)
        let mut right: Vec<Stateful<Div>> = Vec::new();
        let btn = |id: &'static str, label: &str| Btn::new(id, label.to_string());
        match self.phase {
            Phase::Download => right.push(
                btn("dl-start", "Download")
                    .icon(glyph::DOWNLOAD)
                    .accent()
                    .enabled(self.dl.ready())
                    .render(&p, Self::on(cx, Action::DlStart)),
            ),
            Phase::Iso => right.push(
                btn("iso-make", "Make the ISO")
                    .icon(glyph::DISC)
                    .accent()
                    .enabled(self.iso.ready())
                    .render(&p, Self::on(cx, Action::IsoMake)),
            ),
            Phase::Usb => right.push(
                btn("usb-make", "Make the stick")
                    .icon(glyph::USB)
                    .accent()
                    .enabled(self.usb.ready())
                    .render(&p, Self::on(cx, Action::UsbAsk)),
            ),
            Phase::Unlock => {
                let busy = self
                    .unlock
                    .lock()
                    .unwrap()
                    .as_ref()
                    .is_some_and(|s| s.is_none());
                right.push(
                    btn("without-backup", "Without the backup")
                        .enabled(!busy)
                        .tip("Choose everything again in the wizard")
                        .render(&p, Self::on(cx, Action::Go(Phase::Choose))),
                );
                right.push(btn("close", tr("Close", "Zavřít")).render(&p, Self::on(cx, Action::Quit)));
                right.push(
                    btn("unlock", "Open")
                        .accent()
                        .enabled(!busy && !self.unlock_pw.is_empty())
                        .render(&p, Self::on(cx, Action::Unlock)),
                );
            }
            Phase::Choose => {
                right.push(btn("close", tr("Close", "Zavřít")).render(&p, Self::on(cx, Action::Quit)))
            }
            Phase::Wizard(page) => {
                let ok = self.page_ok(page);
                // the last page of the backup: Back up; else Next
                right.push(if page == Page::Save && self.wizard_backup {
                    btn("run-backup", tr("Back up", "Zálohovat"))
                        .icon(glyph::SAVE)
                        .accent()
                        .enabled(ok)
                        .render(&p, Self::on(cx, Action::RunBackup))
                } else {
                    btn("next", "Next")
                        .accent()
                        .enabled(ok)
                        .render(&p, Self::on(cx, Action::Next))
                });
            }
            Phase::BackedUp => {
                right.push(
                    btn("open-backup", tr("Open the folder", "Otevřít složku"))
                        .icon(glyph::FOLDER)
                        .render(&p, Self::on(cx, Action::OpenFolder)),
                );
                right.push(
                    btn("close", tr("Close", "Zavřít"))
                        .accent()
                        .render(&p, Self::on(cx, Action::Quit)),
                );
            }
            Phase::Start => {
                right.push(btn("close", tr("Close", "Zavřít")).render(&p, Self::on(cx, Action::Quit)));
                right.push(
                    btn("run", tr("Run", "Spustit"))
                        .icon(glyph::PLAY)
                        .accent()
                        .enabled(self.licences_ok())
                        .render(&p, Self::on(cx, Action::Start)),
                );
            }
            // the end: Done closes HeMiMizer and removes it (nothing of it stays); Try again runs the failed steps once more
            Phase::Finished if self.restart_at.is_none() && !self.resume_pending => {
                if self.reboot {
                    right.push(
                        btn("reboot", "Restart PC")
                            .icon(glyph::RESTART)
                            .render(&p, Self::on(cx, Action::AskReboot)),
                    );
                }
                if !self.failed_steps.is_empty() {
                    right.push(
                        btn("retry", "Try again")
                            .icon(glyph::RESTART)
                            .tip("Runs only the steps that failed once more")
                            .render(&p, Self::on(cx, Action::Retry)),
                    );
                }
                right.push(
                    btn("done", "Done")
                        .icon(glyph::COMPLETED)
                        .accent()
                        .tip("Closes HeMiMizer and removes it from this PC")
                        .render(&p, Self::on(cx, Action::Done)),
                );
            }
            _ => {}
        }
        out.child(
            row(32.0)
                // the log exists only in Debug builds
                .when(
                    cfg!(debug_assertions) && matches!(self.phase, Phase::Running | Phase::Finished),
                    |d| {
                        d.child(
                            Btn::new("log", tr("Log", "Záznam"))
                                .subtle()
                                .tip(tr(
                                    "What HeMiMizer did, step by step",
                                    "Co HeMiMizer dělal, krok po kroku",
                                ))
                                .render(&p, Self::on(cx, Action::OpenLog)),
                        )
                    },
                )
                .child(div().flex_1())
                .children(right),
        )
    }

    /// The dialog over the page (Erase the USB disk?, Restart the PC?).
    fn dialog(&self, cx: &mut Context<Self>) -> Option<Div> {
        if self.phase == Phase::Usb
            && let Some(d) = self.usb_erase_dialog(cx)
        {
            return Some(d);
        }
        let Some(Dialog::Reboot) = self.dialog.clone() else {
            return None;
        };
        let p = self.p;
        Some(modal(
            &p,
            460.0,
            div()
                .flex()
                .flex_col()
                .gap(px(12.0))
                .child(ui::semibold(tr("Restart the PC?", "Restartovat PC?"), 20.0, p.text))
                .child(text(
                    tr(
                        "Some changes (the PC name, Windows features, scaling, memory integrity) take effect after a restart.",
                        "Některé změny (název PC, funkce Windows, měřítko, integrita paměti) se projeví až po restartu.",
                    ),
                    14.0,
                    p.text,
                )),
            vec![
                Btn::new("dialog-restart", tr("Restart", "Restartovat"))
                    .accent()
                    .render(&p, Self::on(cx, Action::DialogChoice(true))),
                Btn::new("dialog-cancel", tr("Cancel", "Zrušit")).render(&p, Self::on(cx, Action::DialogChoice(false))),
            ],
        ))
    }

    fn act(&mut self, acts: Vec<Action>, window: &mut Window, cx: &mut Context<Self>) {
        for a in acts {
            match a {
                Action::Go(phase) => {
                    self.phase = phase;
                    if phase == Phase::Start {
                        self.start_via_wizard = false;
                    }
                }
                Action::StartWizard(backup) => {
                    self.wizard_backup = backup;
                    self.phase = Phase::Wizard(Page::Hardware);
                    self.reached = 0;
                    self.put_field("search", "", window, cx);
                    if backup {
                        self.backup_done.iter_mut().for_each(|d| *d = None);
                        // the network drives found now: on when there are some, off when none
                        self.found_drives = config::mapped_drives();
                        if let Some(i) = self.backup_items.iter().position(|it| it.id == "drives") {
                            self.backup_on[i] = !self.found_drives.is_empty();
                        }
                    }
                }
                Action::Next => {
                    if let Phase::Wizard(page) = self.phase {
                        let pages = self.pages();
                        let i = pages.iter().position(|x| *x == page).unwrap_or(0);
                        if i + 1 < pages.len() {
                            self.phase = Phase::Wizard(pages[i + 1]);
                            self.reached = self.reached.max(i + 1);
                        } else {
                            // the end of the wizard on the new PC: the choices for this run, then the start page
                            if let Err(e) = self.plan.save() {
                                sys::log(&format!("plan.json: {e}"));
                            }
                            self.start_via_wizard = true;
                            self.phase = Phase::Start;
                        }
                    }
                }
                Action::Prev => {
                    self.phase = match self.phase {
                        Phase::Wizard(page) => {
                            let pages = self.pages();
                            match pages.iter().position(|x| *x == page).unwrap_or(0) {
                                0 => Phase::Choose,
                                i => Phase::Wizard(pages[i - 1]),
                            }
                        }
                        Phase::Start if self.start_via_wizard => Phase::Wizard(Page::Save),
                        _ => Phase::Choose,
                    };
                }
                Action::GoPage(page) => self.phase = Phase::Wizard(page),
                Action::Fold(title) => {
                    if !self.folded.remove(&title) {
                        self.folded.insert(title);
                    }
                }
                Action::Preset(i) => {
                    self.plan.windows = if i == 0 {
                        None
                    } else {
                        Some(self.preset_ids(i))
                    };
                }
                Action::DropLicensed => {
                    self.plan
                        .apps
                        .retain(|id| crate::catalog::find(id).is_none_or(|i| i.license.is_empty()));
                    if let Err(e) = self.plan.save() {
                        sys::log(&format!("plan.json: {e}"));
                    }
                }
                Action::Pick(id, on) => {
                    self.plan.set(id, on);
                    // a program with license terms added: they are to be accepted again
                    if on && crate::catalog::find(id).is_some_and(|i| !i.license.is_empty()) {
                        self.plan.accepted = false;
                    }
                }
                Action::Browser(choice) => {
                    for b in crate::catalog::of(crate::catalog::Group::Browser) {
                        self.plan.set(b.id, Some(b.id) == choice);
                    }
                    if choice
                        .and_then(crate::catalog::find)
                        .is_some_and(|i| !i.license.is_empty())
                    {
                        self.plan.accepted = false;
                    }
                }
                Action::Offline(on) => self.plan.offline = on,
                Action::Accept(on) => {
                    // at the setup: saved at once, the steps read the plan from its file
                    self.plan.accepted = on;
                    if let Err(e) = self.plan.save() {
                        sys::log(&format!("plan.json: {e}"));
                    }
                }
                Action::WinOpt(id, on) => self.plan.set_windows(id, on),
                Action::Shortcut(list, id, on) => {
                    let plan = &mut self.plan;
                    let list = match list {
                        0 => &mut plan.desktop,
                        1 => &mut plan.start_pins,
                        2 => &mut plan.taskbar,
                        _ => &mut plan.startup,
                    };
                    crate::plan::set_in_list(list, id, on);
                }
                Action::AddFolder => {
                    if let Some(d) = rfd::FileDialog::new()
                        .set_title("A folder to back up")
                        .set_parent(window)
                        .pick_folder()
                    {
                        let f = crate::plan::store_folder(&d);
                        if !self.plan.folders.contains(&f) {
                            self.plan.folders.push(f);
                        }
                    }
                }
                Action::RemoveFolder(i) => {
                    if i < self.plan.folders.len() {
                        self.plan.folders.remove(i);
                    }
                }
                Action::BrowseSaveTo => {
                    let mut d = rfd::FileDialog::new()
                        .set_title("Where to save the backup")
                        .set_parent(window);
                    if std::path::Path::new(self.save_to.trim()).is_dir() {
                        d = d.set_directory(self.save_to.trim());
                    }
                    if let Some(dir) = d.pick_folder() {
                        self.put_field("save_to", &dir.display().to_string(), window, cx);
                    }
                }
                Action::ToggleBackup(i) => {
                    self.backup_on[i] = !self.backup_on[i];
                }
                Action::SetTheme(m) => {
                    self.look.theme = m;
                    self.look.save();
                    self.theme_checked = Instant::now()
                        .checked_sub(Duration::from_secs(5))
                        .unwrap_or_else(Instant::now);
                    self.follow_theme(cx);
                }
                Action::Done => {
                    if !self.resume_pending && !self.removed {
                        self.removed = true;
                        steps::remove_myself();
                    }
                    self.quit(window, cx);
                }
                Action::RunBackup => {
                    // the folder chosen for the backup (HeMiMizer.exe is copied there at the end)
                    let to = std::path::PathBuf::from(self.save_to.trim().trim_matches('"'));
                    config::set_save_to(
                        (!to.as_os_str().is_empty() && to != config::exe_dir()).then_some(to),
                    );
                    // what the page did not offer (the settings of programs not chosen) stays out
                    for i in 0..self.backup_items.len() {
                        if !self.backup_visible(self.backup_items[i].id) {
                            self.backup_on[i] = false;
                        }
                    }
                    // the wizard decides the installers and the own folders
                    if let Some(i) = self
                        .backup_items
                        .iter()
                        .position(|it| it.id == crate::backup::INSTALLERS)
                    {
                        self.backup_on[i] = self.plan.offline;
                    }
                    if let Some(i) = self
                        .backup_items
                        .iter()
                        .position(|it| it.id == crate::backup::FOLDERS)
                    {
                        self.backup_on[i] = !self.plan.folders.is_empty();
                    }
                    if let Err(e) = self.plan.save() {
                        sys::log(&format!("plan.json: {e}"));
                    }
                    // the choice is ticked again the next time
                    let ids: Vec<String> = self
                        .backup_items
                        .iter()
                        .zip(&self.backup_on)
                        .filter(|(_, on)| **on)
                        .map(|(i, _)| i.id.to_string())
                        .collect();
                    let _ = crate::backup::save_choice(&ids);
                    let chosen: Vec<usize> = (0..self.backup_items.len())
                        .filter(|&i| self.backup_on[i])
                        .collect();
                    self.backup_done.iter_mut().for_each(|d| *d = None);
                    self.phase = Phase::BackingUp;
                    crate::backup::run(
                        chosen,
                        Some(self.seal_pw.clone()).filter(|p| !p.is_empty()),
                        self.btx.clone(),
                        wake,
                    );
                }
                Action::OpenFolder => {
                    if let Some(d) = config::dir().parent() {
                        sys::shell_open(&d.display().to_string());
                    }
                }
                Action::IsoOpen => self.phase = Phase::Iso,
                Action::IsoBrowse => {
                    if let Some(f) = rfd::FileDialog::new()
                        .set_title("Windows 11 ISO")
                        .add_filter("ISO", &["iso"])
                        .set_parent(window)
                        .pick_file()
                    {
                        self.iso.iso = f.display().to_string();
                    }
                }
                Action::IsoDrivers => {
                    if let Some(d) = rfd::FileDialog::new().set_title("Drivers").set_parent(window).pick_folder() {
                        self.iso.drivers = d.display().to_string();
                    }
                }
                Action::IsoInstallers => {
                    if let Some(d) = rfd::FileDialog::new().set_title("Installers").set_parent(window).pick_folder() {
                        self.iso.installers = d.display().to_string();
                    }
                }
                Action::IsoMake => {
                    self.scroll_top = true;
                    let o = self.iso.options();
                    *self.iso.state.lock().unwrap() = Some(("Starting".into(), None));
                    let state = self.iso.state.clone();
                    std::thread::spawn(move || {
                        let log = |t: String| {
                            if let Some(s) = state.lock().unwrap().as_mut() {
                                s.0 = t;
                            }
                            wake();
                        };
                        let r = crate::iso::build(&o, &log);
                        sys::log(&format!("iso: {r:?}"));
                        *state.lock().unwrap() = Some((String::new(), Some(r)));
                        wake();
                    });
                }
                Action::UsbOpen => {
                    self.phase = Phase::Usb;
                    self.usb.disks = crate::usb::disks();
                    if self.usb.disks.len() == 1 {
                        self.usb.disk = Some(self.usb.disks[0].number);
                    }
                }
                Action::UsbAsk => self.usb.asking = true,
                Action::UsbCancel => self.usb.asking = false,
                Action::DlOpen => self.phase = Phase::Download,
                Action::DlBrowse => {
                    if let Some(d) = rfd::FileDialog::new()
                        .set_title("Save the ISO to")
                        .set_parent(window)
                        .pick_folder()
                    {
                        self.put_field("dl_folder", &d.display().to_string(), window, cx);
                    }
                }
                Action::DlStart => self.dl.start(),
                Action::DlStop => crate::msiso::stop(),
                Action::IsoCancel => crate::iso::cancel(),
                Action::DlToUsb(iso) => {
                    self.usb.iso = iso;
                    self.phase = Phase::Usb;
                    self.usb.disks = crate::usb::disks();
                    if self.usb.disks.len() == 1 {
                        self.usb.disk = Some(self.usb.disks[0].number);
                    }
                }
                Action::DlToIso(iso) => {
                    self.iso.iso = iso;
                    self.phase = Phase::Iso;
                }
                Action::UsbRefresh => {
                    self.usb.disks = crate::usb::disks();
                    self.usb.asking = false;
                }
                Action::UsbBrowse => {
                    if let Some(f) = rfd::FileDialog::new()
                        .set_title("Windows ISO")
                        .add_filter("ISO", &["iso"])
                        .set_parent(window)
                        .pick_file()
                    {
                        self.usb.iso = f.display().to_string();
                    }
                }
                Action::UsbMake => {
                    let o = self.usb.options();
                    *self.usb.state.lock().unwrap() = Some(("Starting".into(), None));
                    self.usb.asking = false;
                    let state = self.usb.state.clone();
                    std::thread::spawn(move || {
                        let log = |t: String| {
                            if let Some(s) = state.lock().unwrap().as_mut() {
                                s.0 = t;
                            }
                            wake();
                        };
                        let r = crate::usb::make(&o, &log);
                        sys::log(&format!("usb: {r:?}"));
                        *state.lock().unwrap() = Some((String::new(), Some(r)));
                        wake();
                    });
                }
                Action::Retry => {
                    // only the failed steps, in their order; what is done (installed.txt) is not done twice
                    self.chosen = std::mem::take(&mut self.failed_steps);
                    self.fresh = false;
                    self.start();
                }
                Action::Unlock => {
                    *self.unlock.lock().unwrap() = Some(None);
                    let (state, mut pw) = (self.unlock.clone(), self.unlock_pw.clone());
                    std::thread::spawn(move || {
                        let r = crate::crypto::unseal(&pw);
                        crate::crypto::wipe(&mut pw);
                        let ok = r.is_ok();
                        *state.lock().unwrap() = Some(Some(r));
                        // opened: HeMiMizer starts again, now with the settings of the backup
                        if ok {
                            if let Ok(exe) = std::env::current_exe() {
                                let _ = std::process::Command::new(exe).spawn();
                            }
                            QUIT.store(true, Ordering::Relaxed);
                        }
                        wake();
                    });
                }
                Action::Pack => {
                    *self.pack.lock().unwrap() = Some(None);
                    let state = self.pack.clone();
                    std::thread::spawn(move || {
                        let r = crate::backup::pack();
                        sys::log(&format!("pack: {r:?}"));
                        *state.lock().unwrap() = Some(Some(r));
                        wake();
                    });
                }
                Action::Start => {
                    if self.phase == Phase::Start {
                        self.start();
                    }
                }
                Action::Quit => self.quit(window, cx),
                Action::AskReboot => self.dialog = Some(Dialog::Reboot),
                Action::DialogChoice(restart) => {
                    self.dialog = None;
                    if restart {
                        let _ = sys::exec("shutdown.exe", &["/r", "/t", "0"]);
                    }
                }
                Action::About(on) => {
                    self.about = on;
                    self.dd_open = None;
                    self.scroll.set_offset(point(px(0.0), px(0.0)));
                }
                Action::SetUpdates(on) => {
                    self.look.no_updates = !on;
                    self.look.save();
                    if on {
                        self.check_updates();
                    }
                }
                Action::SetUpdateHours(h) => {
                    // counted from the last question to GitHub, so the new choice holds at once
                    self.look.update_hours = h;
                    self.look.save();
                }
                Action::SelfUpdate => {
                    crate::selfupdate::update(self.upd.clone(), wake, || {
                        QUIT.store(true, Ordering::Relaxed);
                        wake();
                    });
                }
                Action::Open(t) => sys::shell_open(&t),
                Action::OpenLog => {
                    let log = sys::log_path();
                    if log.exists() {
                        sys::shell_open(&log.display().to_string());
                    }
                }
                Action::SetLogging(on) => {
                    self.look.logging = on;
                    self.look.save();
                    // a Debug build always writes its own log
                    if !cfg!(debug_assertions) {
                        if on {
                            sys::log_on();
                            sys::log(&format!(
                                "Logging on, HeMiMizer {}",
                                env!("CARGO_PKG_VERSION")
                            ));
                        } else {
                            sys::log_close();
                        }
                    }
                }
                Action::OpenSettingsFolder => {
                    if let Some(d) = crate::look::dir() {
                        let _ = std::fs::create_dir_all(&d);
                        let _ = std::process::Command::new(sys::program("explorer.exe"))
                            .arg(&d)
                            .spawn();
                    }
                }
                Action::OpenLicences => {
                    let file = std::env::temp_dir().join("HeMiMizer-ThirdPartyNotices.txt");
                    if std::fs::write(&file, include_str!("../assets/ThirdPartyNotices.txt"))
                        .is_ok()
                    {
                        sys::shell_open(&file.display().to_string());
                    }
                }
                Action::DefaultApps(app) => programs::open_default_apps(app),
                Action::RestartNow => {
                    let _ = sys::exec("shutdown.exe", &["/r", "/t", "0"]);
                }
                Action::CancelRestart => {
                    self.restart_at = None;
                    self.notes.push(
                        tr(
                            "HeMiMizer continues by itself after the next restart and sign-in.",
                            "HeMiMizer pokračuje sám po příštím restartu a přihlášení.",
                        )
                        .into(),
                    );
                }
                Action::BrowseDriver(i) => {
                    if let Some(f) = pick_exe(&self.driver_paths[i], window) {
                        self.put_field(&format!("drv{i}"), &f, window, cx);
                    }
                }
                Action::BrowseFile(i) => {
                    let current = self
                        .need_files
                        .as_ref()
                        .and_then(|l| l.get(i))
                        .map(|r| r.3.clone())
                        .unwrap_or_default();
                    if let Some(f) = pick_exe(&current, window) {
                        self.put_field(&format!("need{i}"), &f, window, cx);
                    }
                }
                Action::PickOc(i) => {
                    let docs = crate::sys::documents();
                    let picked = rfd::FileDialog::new()
                        .set_title("Choose the OC profile exported in Adrenalin")
                        .add_filter("XML", &["xml"])
                        .set_directory(&docs)
                        .set_parent(window)
                        .pick_file();
                    if let Some(f) = picked {
                        let to = config::dir().join("OC.xml");
                        let r = std::fs::create_dir_all(config::dir())
                            .and_then(|()| std::fs::copy(&f, &to))
                            .map(|_| format!("{} → OC.xml", f.display()))
                            .map_err(|e| e.to_string());
                        self.backup_done[i] = Some(r);
                    }
                }
                Action::RetryDownloads => {
                    self.need_files = None;
                    self.forget_fields("need");
                    *downloads::REPLY.lock().unwrap() = Some(downloads::Reply::Retry);
                }
                Action::ContinueDownloads => {
                    let files = self
                        .need_files
                        .take()
                        .unwrap_or_default()
                        .into_iter()
                        .filter_map(|(id, _, _, path)| {
                            let p = std::path::PathBuf::from(path.trim().trim_matches('"'));
                            p.is_file().then_some((id, p))
                        })
                        .collect();
                    self.forget_fields("need");
                    *downloads::REPLY.lock().unwrap() = Some(downloads::Reply::Continue(files));
                }
                Action::Dropdown(id) => {
                    self.dd_open = id;
                    self.dd_lit = None;
                    self.menu = None;
                    self.dd_scroll = ScrollHandle::new();
                    if id.is_some() {
                        window.focus(&self.focus, cx);
                    }
                }
                Action::DlChoose(product, arch) => self.dl.choose(product, arch),
                Action::DlLang(sku) => self.dl.lang = sku,
                Action::Edit(f) => f(self),
            }
        }
        cx.notify();
    }

    /// The text fields made for rows that are gone (the files that failed to download) are made anew next time.
    fn forget_fields(&mut self, prefix: &str) {
        self.fields.retain(|k, _| !k.starts_with(prefix));
    }

    /// The window closes (Close, Done, the backup opened, the own update started).
    fn quit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.closing = true;
        self.on_exit();
        window.remove_window();
        cx.quit();
    }

    /// × of the window: in the middle of the work asked once (a half-installed program would stay); after the last
    /// run HeMiMizer removes itself. True: the window may close.
    fn close_requested(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.closing {
            return true;
        }
        if self.phase == Phase::Running && !self.close_warned {
            self.close_warned = true;
            cx.notify();
            return false;
        }
        // the last run is over: HeMiMizer removes itself when the window closes (a Debug build keeps its log)
        if self.phase == Phase::Finished && !self.resume_pending && !self.removed {
            self.removed = true;
            steps::remove_myself();
        }
        self.closing = true;
        self.on_exit();
        cx.quit();
        true
    }

    /// What goes when the window closes.
    fn on_exit(&mut self) {
        // a download of Windows that runs ends with the window
        crate::msiso::stop();
        // what HeMiMizer left in %TEMP% goes: the session of the Windows download, the folder an ISO was opened into,
        // staging folders an error left, the licences shown (not while a stick or an ISO is being made – its ISO is open)
        if !self.iso.running() && !self.usb.running() {
            let temp = std::env::temp_dir();
            let _ = std::fs::remove_dir_all(temp.join("HeMiMizer"));
            let _ = std::fs::remove_file(temp.join("HeMiMizer-ThirdPartyNotices.txt"));
            for e in std::fs::read_dir(&temp).into_iter().flatten().flatten() {
                let n = e.file_name().to_string_lossy().to_string();
                if (n.starts_with("HeMiMizer-hemidock-") || n.starts_with("HeMiMizer-pins-"))
                    && e.path().is_dir()
                {
                    let _ = std::fs::remove_dir_all(e.path());
                }
            }
        }
        // the typed passwords do not stay in memory
        crate::crypto::wipe(&mut self.seal_pw);
        crate::crypto::wipe(&mut self.seal_pw2);
        crate::crypto::wipe(&mut self.unlock_pw);
    }

    /// The look at the threads, the theme, the updates and the restart; true while something works (looked at often).
    fn tick(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let mut changed = DIRTY.swap(false, Ordering::Relaxed);
        changed |= self.poll();
        changed |= self.follow_theme(cx);
        self.follow_updates();
        if QUIT.swap(false, Ordering::Relaxed) {
            self.quit(window, cx);
            return false;
        }
        if self.restart_at.is_some_and(|t| Instant::now() >= t) {
            self.restart_at = None;
            let _ = sys::exec("shutdown.exe", &["/r", "/t", "0"]);
        }
        let working = matches!(self.phase, Phase::Running | Phase::BackingUp)
            || self.restart_at.is_some()
            || self.usb.running()
            || self.iso.running()
            || self.dl.running()
            || (self.plan_fresh && matches!(self.phase, Phase::Wizard(_)));
        self.fit_window(window);
        if changed || working {
            cx.notify();
        }
        working
    }

    /// The content of a page taller than the window: the window grows to show it all (at most to the height of the
    /// screen, moved up when it would reach under it); the rest scrolls.
    fn fit_window(&mut self, window: &mut Window) {
        if self.about || self.hwnd == 0 {
            return;
        }
        let page = self.page_key();
        let over = f32::from(self.scroll.max_offset().y);
        let content = f32::from(self.scroll.bounds().size.height) + over;
        let grew = page != self.fit.0 || content > self.fit.1 + 1.0;
        if over <= 1.0 || !grew {
            if page != self.fit.0 {
                self.fit = (page, content);
            }
            return;
        }
        self.fit = (page, content);
        if let Some(height) = grow_window(self.hwnd, over + 4.0, window.scale_factor()) {
            // gpui sets the size itself (a size set from outside is not laid out again)
            let now = window.viewport_size();
            window.resize(size(now.width, now.height + px(height)));
        }
    }

    /// Every page starts at its top: the key of the page shown.
    fn page_key(&self) -> usize {
        match self.phase {
            Phase::Wizard(page) => 10 + page as usize,
            Phase::Choose | Phase::Unlock => 0,
            Phase::Usb => 5,
            Phase::Iso => 6,
            Phase::Download => 7,
            Phase::BackingUp | Phase::BackedUp => 1,
            Phase::Start => 2,
            Phase::Running => 3,
            Phase::Finished => 4,
        }
    }

    /// A key in an open combo box: a letter jumps to the next item with it, the arrows move, Enter chooses.
    fn list_key(&mut self, e: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if self.dd_open.is_none() {
            return;
        }
        let items: Vec<&str> = self.dd_items.iter().map(String::as_str).collect();
        let Some(c) = e.keystroke.key_char.as_ref().and_then(|t| t.chars().next()) else {
            return;
        };
        if c.is_control() || c.is_whitespace() {
            return;
        }
        let from = self.dd_lit.unwrap_or(0);
        if let Some(i) = ui::next_with_letter(&items, from, c) {
            self.dd_lit = Some(i);
            self.dd_scroll.scroll_to_item(i);
            cx.notify();
        }
        let _ = window;
    }

    fn list_move(&mut self, by: isize, cx: &mut Context<Self>) {
        let n = self.dd_items.len();
        if n == 0 {
            return;
        }
        let at = self.dd_lit.map_or(0, |i| (i as isize + by).rem_euclid(n as isize) as usize);
        self.dd_lit = Some(at);
        self.dd_scroll.scroll_to_item(at);
        cx.notify();
    }

    fn list_confirm(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let (Some(i), Some(pick)) = (self.dd_lit, self.dd_pick.clone()) {
            self.dd_open = None;
            self.act(vec![pick(i)], window, cx);
        }
    }
}

/// A dialog of WinUI over the dimmed window: the content, then the buttons of the same width on the darker foot.
fn modal(p: &Palette, width: f32, content: Div, buttons: Vec<Stateful<Div>>) -> Div {
    let body = div()
        .id("dialog")
        .occlude()
        .w(px(width))
        .bg(p.dialog)
        .border_1()
        .border_color(p.card_stroke)
        .rounded(px(ui::CONTROL_RADIUS))
        .shadow_lg()
        .flex()
        .flex_col()
        .child(div().px(px(24.0)).pt(px(22.0)).pb(px(24.0)).child(content))
        .child(
            div()
                .bg(p.dialog_foot)
                .rounded_b(px(ui::CONTROL_RADIUS))
                .p(px(24.0))
                .flex()
                .flex_row()
                .gap(px(8.0))
                .children(buttons.into_iter().map(|b| b.flex_1())),
        );
    div()
        .absolute()
        .top_0()
        .left_0()
        .size_full()
        .bg(p.smoke)
        .flex()
        .items_center()
        .justify_center()
        .child(body)
}

/// Set from a thread: the window closes (the backup opened in a new HeMiMizer, the own update started).
static QUIT: AtomicBool = AtomicBool::new(false);

/// The Open dialog of Windows for an installer (.exe / .msi), starting in the folder of `current`.
fn pick_exe(current: &str, window: &Window) -> Option<String> {
    let mut d = rfd::FileDialog::new()
        .set_title(tr("Choose the installer", "Vyber instalační program"))
        .add_filter(tr("Installers", "Instalační programy"), &["exe", "msi"])
        .set_parent(window);
    if let Some(dir) = std::path::Path::new(current.trim())
        .parent()
        .filter(|d| d.is_dir())
    {
        d = d.set_directory(dir);
    } else if let Some(dir) = config::dir().parent() {
        d = d.set_directory(dir);
    }
    d.pick_file().map(|p| p.display().to_string())
}

/// The window `over` logical pixels taller, as far as the screen allows (the taskbar stays free), moved up when it
/// would reach under the screen.
fn grow_window(hwnd: isize, over: f32, scale: f32) -> Option<f32> {
    use windows_sys::Win32::Foundation::{HWND, RECT};
    use windows_sys::Win32::Graphics::Gdi::{
        GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromWindow,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GetWindowRect, IsZoomed, SWP_NOACTIVATE, SWP_NOSIZE, SWP_NOZORDER, SetWindowPos,
    };
    let h = hwnd as HWND;
    // SAFETY: `h` is the window of the app; RECT and MONITORINFO are plain data (its size set) that live through the
    // calls
    unsafe {
        if IsZoomed(h) != 0 {
            return None;
        }
        let mut r: RECT = std::mem::zeroed();
        if GetWindowRect(h, &mut r) == 0 {
            return None;
        }
        let mut info: MONITORINFO = std::mem::zeroed();
        info.cbSize = size_of::<MONITORINFO>() as u32;
        if GetMonitorInfoW(MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST), &mut info) == 0 {
            return None;
        }
        let work = info.rcWork;
        let height = r.bottom - r.top;
        let want = (height + (over * scale).ceil() as i32).min(work.bottom - work.top);
        if want <= height + 1 {
            return None;
        }
        // the window moves up first when it would reach below the work area
        if r.top + want > work.bottom {
            SetWindowPos(
                h,
                std::ptr::null_mut(),
                r.left,
                (work.bottom - want).max(work.top),
                0,
                0,
                SWP_NOZORDER | SWP_NOACTIVATE | SWP_NOSIZE,
            );
        }
        Some((want - height) as f32 / scale)
    }
}

/// The first part of a description for its card (up to " – ", "; " or the end of the first sentence) and whether
/// there is more of it.
fn short_line(full: &str) -> (&str, bool) {
    let cut = [" – ", "; ", ". "]
        .iter()
        .filter_map(|s| full.find(s))
        .min();
    match cut {
        Some(i) if i > 0 => (&full[..i], true),
        _ => (full, false),
    }
}

/// Cards in two columns of the same width (a long list fits on one screen).
fn two_columns(items: impl Iterator<Item = AnyElement>) -> Div {
    let items: Vec<AnyElement> = items.collect();
    let mut out = div().w_full().flex().flex_col().gap(px(6.0));
    let mut it = items.into_iter();
    while let Some(a) = it.next() {
        let b = it.next();
        out = out.child(
            div()
                .w_full()
                .flex()
                .flex_row()
                .gap(px(6.0))
                .child(div().flex_1().min_w_0().flex().child(a))
                .child(div().flex_1().min_w_0().flex().when_some(b, |d, b| d.child(b))),
        );
    }
    out
}

/// The window of Windows behind the GPUI window.
fn window_hwnd(window: &Window) -> isize {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    match HasWindowHandle::window_handle(window).map(|h| h.as_raw()) {
        Ok(RawWindowHandle::Win32(w)) => w.hwnd.get(),
        _ => 0,
    }
}

/// The light or dark theme of the components (tooltips, the spinner, the scroll bars, the text fields).
fn apply_component_theme(p: &Palette, cx: &mut App) {
    use gpui_kit::component::theme::{Theme, ThemeMode};
    Theme::change(
        if p.light {
            ThemeMode::Light
        } else {
            ThemeMode::Dark
        },
        None,
        cx,
    );
}

impl Render for HeMiMizerApp {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = self.p;
        if std::mem::take(&mut self.scroll_top) {
            self.scroll.set_offset(point(px(0.0), px(0.0)));
        }
        // every page starts at its top
        let key = self.page_key();
        if key != self.fit.0 && !self.about {
            self.scroll.set_offset(point(px(0.0), px(0.0)));
        }
        let header = self.header(cx);
        let page: AnyElement = if self.about {
            self.about_page(cx).into_any_element()
        } else {
            match self.phase {
                Phase::Choose => self.choose_page(cx).into_any_element(),
                Phase::Unlock => self.unlock_page(window, cx).into_any_element(),
                Phase::Usb => self.usb_page(window, cx).into_any_element(),
                Phase::Iso => self.iso_page(window, cx).into_any_element(),
                Phase::Download => self.dl_page(window, cx).into_any_element(),
                Phase::Wizard(page) => self.wizard_page(page, window, cx).into_any_element(),
                Phase::BackingUp | Phase::BackedUp => self.backup_page(window, cx).into_any_element(),
                Phase::Start => self.start_page(window, cx).into_any_element(),
                Phase::Running => div()
                    .flex()
                    .flex_col()
                    .gap(px(10.0))
                    .when_some(self.need_files_page(window, cx), |d, n| d.child(n))
                    .child(self.progress_page())
                    .into_any_element(),
                Phase::Finished => self.result_page(cx).into_any_element(),
            }
        };
        let footer = (!self.about).then(|| {
            div()
                .flex_none()
                .px(px(28.0))
                .pt(px(10.0))
                .pb(px(16.0))
                .flex()
                .flex_col()
                .gap(px(8.0))
                .when(self.close_warned && self.phase == Phase::Running, |d| {
                    d.child(info_bar(
                        &p,
                        Tone::Caution,
                        tr(
                            "HeMiMizer is still working – closing it now could leave a program half installed. Close once more to quit anyway.",
                            "HeMiMizer ještě pracuje – zavřením by mohl zůstat program napůl nainstalovaný. Zavři ještě jednou, pokud přesto chceš skončit.",
                        ),
                        None,
                    ))
                })
                .child(self.footer(cx))
        });
        let dialog = self.dialog(cx);
        let menu = self.menu.as_ref().map(|m| {
            let close: ui::OnPick = {
                let this = cx.weak_entity();
                Rc::new(move |_, cx| {
                    let _ = this.update(cx, |app, cx| {
                        app.menu = None;
                        cx.notify();
                    });
                })
            };
            ui::popup_menu(&p, m, close)
        });
        div()
            .id("root")
            .track_focus(&self.focus)
            .key_context(if self.dd_open.is_some() { "HeMiMizerList" } else { "HeMiMizer" })
            .size_full()
            .relative()
            .flex()
            .flex_col()
            // Mica shows through where Windows 11 has it; older Windows: the color of the theme
            .when(!theme::mica(), |d| d.bg(p.bg))
            .font_family(theme::fonts().body)
            .text_color(p.text)
            .on_action(cx.listener(|this, _: &Escape, window, cx| {
                if this.menu.take().is_some() || this.dd_open.take().is_some() {
                    cx.notify();
                } else if this.dialog.is_some() {
                    this.act(vec![Action::DialogChoice(false)], window, cx);
                } else if this.about {
                    this.act(vec![Action::About(false)], window, cx);
                }
            }))
            .on_action(cx.listener(|this, _: &Confirm, window, cx| this.list_confirm(window, cx)))
            .on_action(cx.listener(|this, _: &ListUp, _, cx| this.list_move(-1, cx)))
            .on_action(cx.listener(|this, _: &ListDown, _, cx| this.list_move(1, cx)))
            .on_key_down(cx.listener(|this, e: &KeyDownEvent, window, cx| this.list_key(e, window, cx)))
            .child(
                div()
                    .flex_none()
                    .px(px(28.0))
                    .pt(px(14.0))
                    .child(header),
            )
            .child(
                div()
                    .id("page")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .track_scroll(&self.scroll)
                    .child(div().px(px(28.0)).pb(px(4.0)).child(page)),
            )
            .when_some(footer, |d, f| d.child(f))
            .when_some(dialog, |d, dl| d.child(dl))
            .when_some(menu, |d, m| d.child(m))
    }
}
