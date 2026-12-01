//! The page "Make a custom Windows ISO" of the window (the work is in iso.rs).

use super::usb_page::RegionLists;
use super::{Action, HeMiMizerApp};
use crate::iso::{self, Compress};
use crate::theme::glyph;
use crate::widgets::{Btn, Tone, card, dropdown, info_bar, info_icon, section};
use eframe::egui::{self, RichText, vec2};
use std::sync::{Arc, Mutex};

pub type Shared<T> = Arc<Mutex<Option<T>>>;

/// What Easy does (behind its "i").
const EASY_TEXT: &str = "Only Store, Windows Security, Terminal, Notepad, Photos, Media Player, Snipping Tool and Calculator stay; Microsoft Edge goes \
(WebView2, which apps need, stays). No ads, promoted apps, Spotlight, AI or OneDrive. Installs without TPM 2.0 and a Microsoft account, \
with the previous Windows Setup and without the privacy questions.";

/// The note of the apps of PC makers and devices (behind its "i").
const VENDOR_TEXT: &str = "Each goes in only on a PC of that maker (or with that board), or with such a device plugged in. Lenovo Vantage, MyASUS and \
Dell SupportAssist are only in the Microsoft Store â€“ on those PCs Windows Update usually brings them by itself. Razer Synapse cannot be \
installed quietly; GIGABYTE Control Center cannot be downloaded by a program.";

/// The compressions offered in Custom, with their names.
const COMPRESS: [(Compress, &str); 3] = [
    (Compress::Recovery, "Smallest â€“ install.esd (slowest)"),
    (Compress::Max, "Small â€“ install.wim"),
    (Compress::Fast, "Quick â€“ install.wim (biggest)"),
];

#[derive(Default)]
pub struct IsoUi {
    pub iso: String,
    /// the editions of the ISO read: None = not yet, Some(Err) = not readable
    pub editions: Shared<Result<Vec<(u32, String)>, String>>,
    /// the ISO whose editions are read (or being read)
    pub read_for: String,
    /// the indexes of the editions chosen (empty = the default one is chosen when they are read)
    pub picked: Vec<u32>,
    pub custom: bool,
    /// Custom: the ids of the settings on, and of the apps removed
    pub chosen: Vec<String>,
    pub apps: Vec<String>,
    pub compress: Compress,
    pub deep_clean: bool,
    pub drivers: String,
    /// winget ids, as typed
    pub winget: String,
    /// the winget ids of the most used apps ticked (iso_apps::POPULAR)
    pub popular: Vec<String>,
    /// the drivers ticked (iso_apps::DRIVERS)
    pub driver_dl: Vec<String>,
    /// the apps of PC makers and devices ticked (iso_apps::VENDOR)
    pub vendor: Vec<String>,
    pub installers: String,
    pub add_hemimizer: bool,
    /// Custom: the answer file of the setup (autounattend.xml)
    pub local: bool,
    pub user: String,
    pub region_on: bool,
    pub culture: String,
    pub time_zone: String,
    pub no_privacy: bool,
    pub classic_setup: bool,
    pub out: String,
    /// None = not started; Some((what it does now, None while it runs / the result))
    pub state: Shared<(String, Option<Result<String, String>>)>,
}

impl IsoUi {
    pub fn new() -> IsoUi {
        let out = crate::sys::known_folder(&windows_sys::Win32::UI::Shell::FOLDERID_Downloads)
            .unwrap_or_else(crate::sys::profile)
            .join("Windows 11 HeMiMizer.iso");
        IsoUi {
            chosen: iso::easy(),
            apps: iso::default_apps(),
            deep_clean: true,
            user: "user".into(),
            no_privacy: true,
            classic_setup: true,
            out: out.display().to_string(),
            ..Default::default()
        }
    }

    pub fn running(&self) -> bool {
        self.state
            .lock()
            .unwrap()
            .as_ref()
            .is_some_and(|(_, r)| r.is_none())
    }

    fn iso_path(&self) -> std::path::PathBuf {
        self.iso.trim().trim_matches('"').into()
    }

    /// The editions chosen that the ISO has: (index, name).
    fn picked_editions(&self) -> Vec<(u32, String)> {
        match self.editions.lock().unwrap().as_ref() {
            Some(Ok(v)) => v
                .iter()
                .filter(|(i, _)| self.picked.contains(i))
                .cloned()
                .collect(),
            _ => Vec::new(),
        }
    }

    fn bad_winget(&self) -> Vec<String> {
        iso::winget_ids(&self.winget)
            .into_iter()
            .filter(|i| !iso::valid_winget(i))
            .collect()
    }

    pub fn ready(&self) -> bool {
        self.iso_path().is_file()
            && !self.picked_editions().is_empty()
            && !self.out.trim().is_empty()
            && self.bad_winget().is_empty()
            && (!self.custom
                || !self.local
                || (!self.user.trim().is_empty() && crate::usb::valid_user(&self.user)))
            && (!self.custom
                || !self.region_on
                || (!self.culture.is_empty() && !self.time_zone.is_empty()))
            && !self.running()
            && iso::space_problem(&self.options()).is_none()
    }

    pub fn options(&self) -> iso::Options {
        let (chosen, apps, compress, deep_clean) = if self.custom {
            (
                self.chosen.clone(),
                self.apps.clone(),
                self.compress,
                self.deep_clean,
            )
        } else {
            // Easy: the recommended settings, as small as it gets (cleaned, install.esd)
            (iso::easy(), Vec::new(), Compress::Recovery, true)
        };
        let c = self.custom;
        iso::Options {
            iso: self.iso_path(),
            editions: self.picked_editions(),
            out: self.out.trim().trim_matches('"').into(),
            easy: !self.custom,
            apps,
            chosen,
            drivers: self.drivers.trim().to_string(),
            winget: {
                // the ticked ones first, then the typed ones (each once)
                let mut ids: Vec<String> = crate::iso_apps::POPULAR
                    .iter()
                    .map(|(i, _, _)| i.to_string())
                    .filter(|i| self.popular.contains(i))
                    .chain(
                        crate::iso_apps::VENDOR
                            .iter()
                            .map(|v| v.0.to_string())
                            .filter(|i| self.vendor.contains(i)),
                    )
                    .collect();
                for i in iso::winget_ids(&self.winget) {
                    if !ids.iter().any(|x| x.eq_ignore_ascii_case(&i)) {
                        ids.push(i);
                    }
                }
                ids
            },
            driver_dl: self.driver_dl.clone(),
            installers: self.installers.trim().to_string(),
            add_hemimizer: self.add_hemimizer,
            compress,
            deep_clean,
            // Easy: the previous Setup and no privacy questions; the rest only in Custom
            local_user: if c && self.local {
                self.user.trim().to_string()
            } else {
                String::new()
            },
            region: (c && self.region_on).then(|| crate::usb::Region {
                culture: self.culture.clone(),
                time_zone: self.time_zone.clone(),
            }),
            no_privacy: !c || self.no_privacy,
            classic_setup: !c || self.classic_setup,
        }
    }

    /// The editions of a newly chosen ISO are read in the background.
    pub fn read_editions(&mut self, ctx: &egui::Context) {
        let path = self.iso_path();
        if self.iso == self.read_for || !path.is_file() {
            return;
        }
        self.read_for = self.iso.clone();
        self.picked.clear();
        *self.editions.lock().unwrap() = None;
        let (slot, ctx) = (self.editions.clone(), ctx.clone());
        std::thread::spawn(move || {
            let r = iso::editions(&path);
            *slot.lock().unwrap() = Some(r);
            ctx.request_repaint();
        });
    }
}

/// A checkbox with an "i" that shows its detail; returns the new state when it was clicked.
fn check(
    ui: &mut egui::Ui,
    p: &crate::theme::Palette,
    on: bool,
    title: &str,
    detail: &str,
) -> Option<bool> {
    let mut v = on;
    let changed = ui
        .horizontal(|ui| {
            let c = ui
                .checkbox(&mut v, RichText::new(title).size(13.5).color(p.text))
                .changed();
            if !detail.is_empty() {
                info_icon(ui, p, detail);
            }
            c
        })
        .inner;
    changed.then_some(v)
}

/// A section title with an "i" beside it.
fn section_i(ui: &mut egui::Ui, p: &crate::theme::Palette, title: &str, detail: &str) {
    ui.horizontal(|ui| {
        ui.label(
            RichText::new(title)
                .font(crate::theme::semibold(14.0))
                .color(p.text),
        );
        info_icon(ui, p, detail);
    });
    ui.add_space(4.0);
}

/// Checkboxes in `n` columns (filled column by column): (id, name, detail) â€“ `list` holds the ids ticked.
fn columns(
    ui: &mut egui::Ui,
    p: &crate::theme::Palette,
    n: usize,
    items: &[(&str, &str, &str)],
    list: &mut Vec<String>,
) {
    if items.is_empty() {
        return;
    }
    let per = items.len().div_ceil(n);
    ui.columns(n, |cols| {
        for (k, (id, name, detail)) in items.iter().enumerate() {
            let ui = &mut cols[k / per];
            if let Some(on) = check(ui, p, list.iter().any(|x| x == id), name, detail) {
                flip(list, id, on);
            }
        }
    });
}

fn flip(list: &mut Vec<String>, id: &str, on: bool) {
    list.retain(|c| c != id);
    if on {
        list.push(id.to_string());
    }
}

impl HeMiMizerApp {
    pub(super) fn iso_page(&mut self, ui: &mut egui::Ui, acts: &mut Vec<Action>) {
        let p = self.p;
        let state = self.iso.state.lock().unwrap().clone();
        let running = matches!(&state, Some((_, None)));
        // the state stays on top of the page (with its progress), the choices below it
        if let Some((now, r)) = &state {
            match r {
                None => {
                    card(ui, &p, |ui| {
                        ui.horizontal(|ui| {
                            ui.add(egui::Spinner::new().size(16.0).color(p.accent_text));
                            ui.label(RichText::new(now.as_str()).size(14.0).color(p.text));
                        });
                        if let Some(pc) = iso::percent(now.as_bytes()) {
                            ui.add_space(6.0);
                            ui.add(
                                egui::ProgressBar::new(pc / 100.0)
                                    .desired_height(6.0)
                                    .fill(p.accent),
                            );
                        }
                        ui.add_space(4.0);
                        ui.horizontal(|ui| {
                            ui.label(RichText::new("It takes 20â€“60 minutes. The PC can be used meanwhile; do not close HeMiMizer.").size(12.0).color(p.text3));
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                let busy = iso::cancelled();
                                if Btn::new(if busy { "Cancellingâ€¦" } else { "Cancel" }).enabled(!busy).show(ui, &p).clicked() {
                                    acts.push(Action::IsoCancel);
                                }
                            });
                        });
                    });
                }
                Some(Ok(t)) => {
                    info_bar(
                        ui,
                        &p,
                        Tone::Success,
                        &format!("Done: {t}. Make a USB stick from it on the first page."),
                        None,
                    );
                }
                Some(Err(e)) if e == iso::CANCELLED => {
                    info_bar(ui, &p, Tone::Caution, e, None);
                }
                Some(Err(e)) => {
                    info_bar(ui, &p, Tone::Critical, &format!("Not made: {e}"), None);
                }
            };
            ui.add_space(10.0);
        }
        self.iso.read_editions(ui.ctx());
        // the regions and time zones of the answer file: the same lists as the USB page
        self.usb.load_lists(ui.ctx());
        let lists = self.usb.lists.lock().unwrap().clone();
        if self.iso.culture.is_empty()
            && let Some((_, _, here)) = &lists
        {
            self.iso.culture = here.culture.clone();
            self.iso.time_zone = here.time_zone.clone();
        }
        ui.add_enabled_ui(!running, |ui| self.iso_form(ui, acts, lists.as_ref()));
    }

    fn iso_form(&mut self, ui: &mut egui::Ui, acts: &mut Vec<Action>, lists: Option<&RegionLists>) {
        let p = self.p;
        let s = &mut self.iso;
        section(ui, &p, "Windows 11 ISO");
        card(ui, &p, |ui| {
            if Self::path_row(ui, &p, &mut s.iso, "The Windows 11 .iso") {
                acts.push(Action::IsoBrowse);
            }
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                ui.label(RichText::new("No ISO yet?").size(12.0).color(p.text3));
                if Btn::new("Download Windows")
                    .icon(glyph::DOWNLOAD)
                    .subtle()
                    .show(ui, &p)
                    .clicked()
                {
                    acts.push(Action::DlOpen);
                }
            });
        });
        ui.add_space(10.0);
        let eds = s.editions.lock().unwrap().clone();
        if !s.iso.trim().is_empty() {
            section(ui, &p, "Editions");
            card(ui, &p, |ui| match &eds {
                None => {
                    ui.horizontal(|ui| {
                        ui.add(egui::Spinner::new().size(14.0).color(p.accent_text));
                        ui.label(
                            RichText::new("Reading the ISOâ€¦")
                                .size(13.0)
                                .color(p.text2),
                        );
                    });
                }
                Some(Err(e)) => {
                    ui.label(RichText::new(e.as_str()).size(13.0).color(p.critical));
                }
                Some(Ok(v)) => {
                    if s.picked.is_empty()
                        && let Some((i, _)) =
                            v.iter().find(|(_, n)| n.ends_with(" Pro")).or(v.first())
                    {
                        s.picked.push(*i);
                    }
                    for (i, n) in v {
                        let mut on = s.picked.contains(i);
                        if ui
                            .checkbox(&mut on, RichText::new(n.as_str()).size(13.5).color(p.text))
                            .changed()
                        {
                            s.picked.retain(|x| x != i);
                            if on {
                                s.picked.push(*i);
                            }
                        }
                    }
                    ui.horizontal(|ui| {
                        ui.label(RichText::new("More editions = Setup asks which one").size(11.5).color(p.text3));
                        info_icon(ui, &p, "Windows Setup asks which edition to install. Each one adds some time, little size.");
                    });
                }
            });
            ui.add_space(10.0);
        }
        section(ui, &p, "What changes");
        card(ui, &p, |ui| {
            ui.horizontal(|ui| {
                ui.radio_value(
                    &mut s.custom,
                    false,
                    RichText::new("Easy â€“ recommended")
                        .size(13.5)
                        .color(p.text),
                );
                info_icon(ui, &p, EASY_TEXT);
            });
            ui.add_space(4.0);
            ui.radio_value(
                &mut s.custom,
                true,
                RichText::new("Custom â€“ choose yourself")
                    .size(13.5)
                    .color(p.text),
            );
        });
        if s.custom {
            ui.add_space(8.0);
            section(ui, &p, "Settings");
            card(ui, &p, |ui| {
                for item in iso::SETTINGS {
                    if let Some(on) = check(
                        ui,
                        &p,
                        s.chosen.iter().any(|c| c == item.id),
                        item.title,
                        item.detail,
                    ) {
                        flip(&mut s.chosen, item.id, on);
                    }
                }
            });
            ui.add_space(8.0);
            section_i(
                ui,
                &p,
                "Installation",
                "Written into autounattend.xml at the root of the ISO, as Rufus does on a stick.",
            );
            card(ui, &p, |ui| {
                if let Some(on) = check(
                    ui,
                    &p,
                    s.classic_setup,
                    "Previous Windows Setup",
                    "The simpler setup of Windows 10 instead of the new one of Windows 11 24H2; the license page is skipped.",
                ) {
                    s.classic_setup = on;
                }
                ui.horizontal(|ui| {
                    ui.checkbox(&mut s.local, RichText::new("A local account named").size(13.5).color(p.text));
                    ui.add_enabled(s.local, egui::TextEdit::singleline(&mut s.user).char_limit(20).desired_width(160.0).margin(vec2(6.0, 4.0)));
                    info_icon(ui, &p, "Made without a password and without the account questions â€“ set a password later in Settings.");
                });
                if s.local && !crate::usb::valid_user(&s.user) {
                    ui.label(
                        RichText::new("This name cannot be used.")
                            .size(12.0)
                            .color(p.critical),
                    );
                }
                ui.checkbox(
                    &mut s.region_on,
                    RichText::new("Region and time zone")
                        .size(13.5)
                        .color(p.text),
                );
                if s.region_on {
                    match lists {
                        None => {
                            ui.horizontal(|ui| {
                                ui.add_space(24.0);
                                ui.add(egui::Spinner::new().size(12.0).color(p.accent_text));
                                ui.label(
                                    RichText::new("Reading the Windows regionsâ€¦")
                                        .size(12.0)
                                        .color(p.text3),
                                );
                            });
                        }
                        Some((cultures, zones, _)) => {
                            ui.horizontal(|ui| {
                                ui.add_space(24.0);
                                let shown = cultures.iter().find(|(n, _)| *n == s.culture).map(|(_, e)| e.clone()).unwrap_or_else(|| s.culture.clone());
                                egui::ComboBox::from_id_salt("iso-region").selected_text(shown).width(300.0).height(400.0).show_ui(ui, |ui| {
                                    for (n, e) in cultures {
                                        ui.selectable_value(&mut s.culture, n.clone(), e.as_str());
                                    }
                                });
                                info_icon(ui, &p, "The keyboard and the formats of the region; the Windows language is the one in the ISO.");
                            });
                            ui.horizontal(|ui| {
                                ui.add_space(24.0);
                                let shown = zones
                                    .iter()
                                    .find(|(id, _)| *id == s.time_zone)
                                    .map(|(_, d)| d.clone())
                                    .unwrap_or_else(|| s.time_zone.clone());
                                egui::ComboBox::from_id_salt("iso-zone")
                                    .selected_text(shown)
                                    .width(300.0)
                                    .height(400.0)
                                    .show_ui(ui, |ui| {
                                        for (id, d) in zones {
                                            ui.selectable_value(
                                                &mut s.time_zone,
                                                id.clone(),
                                                d.as_str(),
                                            );
                                        }
                                    });
                            });
                        }
                    }
                }
                ui.checkbox(
                    &mut s.no_privacy,
                    RichText::new("No privacy questions (least data collection)")
                        .size(13.5)
                        .color(p.text),
                );
            });
            ui.add_space(8.0);
            section_i(
                ui,
                &p,
                "Remove apps",
                "Microsoft Store, Windows Security, App Installer and the libraries apps need always stay.",
            );
            card(ui, &p, |ui| {
                ui.horizontal(|ui| {
                    if Btn::new("All").subtle().show(ui, &p).clicked() {
                        s.apps = iso::APPS.iter().map(|a| a.id.to_string()).collect();
                    }
                    if Btn::new("Recommended").subtle().show(ui, &p).clicked() {
                        s.apps = iso::default_apps();
                    }
                    if Btn::new("None").subtle().show(ui, &p).clicked() {
                        s.apps.clear();
                    }
                });
                ui.add_space(4.0);
                ui.columns(2, |cols| {
                    let half = iso::APPS.len().div_ceil(2);
                    for (k, a) in iso::APPS.iter().enumerate() {
                        let ui = &mut cols[usize::from(k >= half)];
                        let mut on = s.apps.iter().any(|x| x == a.id);
                        if ui
                            .checkbox(&mut on, RichText::new(a.name).size(13.5).color(p.text))
                            .changed()
                        {
                            flip(&mut s.apps, a.id, on);
                        }
                    }
                });
            });
            ui.add_space(8.0);
            section(ui, &p, "Size");
            card(ui, &p, |ui| {
                let names: Vec<&str> = COMPRESS.iter().map(|(_, n)| *n).collect();
                let now = COMPRESS
                    .iter()
                    .position(|(c, _)| *c == s.compress)
                    .unwrap_or(0);
                if let Some(i) = dropdown(ui, &p, now, &names, 320.0) {
                    s.compress = COMPRESS[i].0;
                }
                ui.add_space(6.0);
                if let Some(on) = check(
                    ui,
                    &p,
                    s.deep_clean,
                    "Clean the image",
                    "Smaller, adds about 15 minutes.",
                ) {
                    s.deep_clean = on;
                }
            });
        }
        ui.add_space(8.0);
        section_i(
            ui,
            &p,
            "Apps (optional)",
            "Downloaded now and built into the ISO, like on a new PC: Windows installs them quietly while it sets itself up â€“ nothing is installed or clicked after the first sign-in.",
        );
        card(ui, &p, |ui| {
            for (k, cat) in crate::iso_apps::CATEGORIES.iter().enumerate() {
                if k > 0 {
                    ui.add_space(6.0);
                }
                ui.label(
                    RichText::new(*cat)
                        .font(crate::theme::semibold(12.5))
                        .color(p.text2),
                );
                let items: Vec<(&str, &str, &str)> = crate::iso_apps::POPULAR
                    .iter()
                    .filter(|a| a.2 == *cat)
                    .map(|a| (a.0, a.1, ""))
                    .collect();
                columns(ui, &p, 3, &items, &mut s.popular);
            }
            ui.add_space(8.0);
            ui.label(
                RichText::new("Other apps from winget (ids, e.g. Spotify.Spotify Discord.Discord)")
                    .size(13.0)
                    .color(p.text),
            );
            ui.add(
                egui::TextEdit::singleline(&mut s.winget)
                    .desired_width(f32::INFINITY)
                    .margin(vec2(8.0, 6.0))
                    .hint_text("Empty = none"),
            );
            let bad = s.bad_winget();
            if !bad.is_empty() {
                ui.label(
                    RichText::new(format!("Not a winget id: {}", bad.join(", ")))
                        .size(12.0)
                        .color(p.critical),
                );
            }
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                ui.label(RichText::new("Your installers").size(13.0).color(p.text));
                info_icon(
                    ui,
                    &p,
                    "A folder with .msi files, or .exe made with Inno Setup, NSIS or WiX.",
                );
            });
            if Self::path_row(ui, &p, &mut s.installers, "Empty = none") {
                acts.push(Action::IsoInstallers);
            }
            ui.add_space(8.0);
            ui.checkbox(
                &mut s.add_hemimizer,
                RichText::new("HeMiMizer on the desktop of the new Windows")
                    .size(13.5)
                    .color(p.text),
            );
        });
        ui.add_space(8.0);
        section_i(
            ui,
            &p,
            "Drivers (optional)",
            "Each goes in only on a PC with that hardware. NVIDIA, AMD and Intel graphics drivers are for x64 PCs.",
        );
        card(ui, &p, |ui| {
            columns(ui, &p, 2, crate::iso_apps::DRIVERS, &mut s.driver_dl);
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                ui.label(RichText::new("Other drivers").size(13.0).color(p.text));
                info_icon(ui, &p, "A folder with .inf files (network, storageâ€¦).");
            });
            if Self::path_row(ui, &p, &mut s.drivers, "Empty = none") {
                acts.push(Action::IsoDrivers);
            }
        });
        ui.add_space(8.0);
        section_i(
            ui,
            &p,
            "Apps of PC makers and devices (optional)",
            VENDOR_TEXT,
        );
        card(ui, &p, |ui| {
            for (title, device) in [
                (
                    "Notebooks, PCs and motherboards â€“ updates and settings",
                    false,
                ),
                ("Mice, keyboards, headsets and other devices", true),
            ] {
                ui.label(
                    RichText::new(title)
                        .font(crate::theme::semibold(12.5))
                        .color(p.text2),
                );
                let items: Vec<(&str, &str, &str)> = crate::iso_apps::VENDOR
                    .iter()
                    .filter(|v| crate::iso_apps::for_device(v.3) == device)
                    .map(|v| (v.0, v.1, v.2))
                    .collect();
                columns(ui, &p, 2, &items, &mut s.vendor);
                ui.add_space(6.0);
            }
        });
        ui.add_space(10.0);
        section(ui, &p, "Save as");
        card(ui, &p, |ui| {
            ui.add(
                egui::TextEdit::singleline(&mut s.out)
                    .desired_width(f32::INFINITY)
                    .margin(vec2(8.0, 6.0)),
            );
        });
        ui.add_space(4.0);
        match iso::space_problem(&s.options()) {
            Some(problem) if s.iso_path().is_file() => {
                ui.label(RichText::new(problem).size(12.0).color(p.critical));
            }
            _ => {
                ui.label(
                    RichText::new("Needs about 25 GB free on the system disk while it works.")
                        .size(12.0)
                        .color(p.text3),
                );
            }
        }
    }
}
