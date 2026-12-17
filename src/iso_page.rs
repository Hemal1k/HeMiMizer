//! The page "Make a custom Windows ISO" of the window (the work is in iso.rs).

use super::usb_page::RegionLists;
use super::{Action, HeMiMizerApp, wake};
use crate::iso::{self, Compress};
use crate::theme::{Palette, glyph};
use crate::ui::{self, Btn, Tone, card, info_bar, row, section, text};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use std::rc::Rc;
use std::sync::{Arc, Mutex};

pub type Shared<T> = Arc<Mutex<Option<T>>>;

/// What Easy does (behind its "i").
const EASY_TEXT: &str = "Only Store, Windows Security, Terminal, Notepad, Photos, Media Player, Snipping Tool and Calculator stay; Microsoft Edge goes \
(WebView2, which apps need, stays). No ads, promoted apps, Spotlight, AI or OneDrive. Installs without TPM 2.0 and a Microsoft account, \
with the previous Windows Setup and without the privacy questions.";

/// The note of the apps of PC makers and devices (behind its "i").
const VENDOR_TEXT: &str = "Each goes in only on a PC of that maker (or with that board), or with such a device plugged in. Lenovo Vantage, MyASUS and \
Dell SupportAssist are only in the Microsoft Store – on those PCs Windows Update usually brings them by itself. Razer Synapse cannot be \
installed quietly; GIGABYTE Control Center cannot be downloaded by a program.";

/// The compressions offered in Custom, with their names.
const COMPRESS: [(Compress, &str); 3] = [
    (Compress::Recovery, "Smallest – install.esd (slowest)"),
    (Compress::Max, "Small – install.wim"),
    (Compress::Fast, "Quick – install.wim (biggest)"),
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

    /// A text field of the page changed.
    pub fn set_field(&mut self, key: &str, v: String) {
        match key {
            "iso_iso" => self.iso = v,
            "iso_user" => self.user = v.chars().take(20).collect(),
            "iso_winget" => self.winget = v,
            "iso_installers" => self.installers = v,
            "iso_drivers" => self.drivers = v,
            "iso_out" => self.out = v,
            _ => {}
        }
    }

    /// The editions of a newly chosen ISO are read in the background.
    pub fn read_editions(&mut self) {
        let path = self.iso_path();
        if self.iso == self.read_for || !path.is_file() {
            return;
        }
        self.read_for = self.iso.clone();
        self.picked.clear();
        *self.editions.lock().unwrap() = None;
        let slot = self.editions.clone();
        std::thread::spawn(move || {
            let r = iso::editions(&path);
            *slot.lock().unwrap() = Some(r);
            wake();
        });
    }
}

/// Which list of the page a checkbox ticks in.
#[derive(Clone, Copy)]
enum List {
    Apps,
    Popular,
    Drivers,
    Vendor,
}

impl List {
    fn of(self, s: &IsoUi) -> &Vec<String> {
        match self {
            List::Apps => &s.apps,
            List::Popular => &s.popular,
            List::Drivers => &s.driver_dl,
            List::Vendor => &s.vendor,
        }
    }
    fn of_mut(self, s: &mut IsoUi) -> &mut Vec<String> {
        match self {
            List::Apps => &mut s.apps,
            List::Popular => &mut s.popular,
            List::Drivers => &mut s.driver_dl,
            List::Vendor => &mut s.vendor,
        }
    }
}

fn flip(list: &mut Vec<String>, id: &str, on: bool) {
    list.retain(|c| c != id);
    if on {
        list.push(id.to_string());
    }
}

/// A section title with an "i" beside it.
fn section_i(p: &Palette, title: &str, detail: &str) -> Div {
    row(24.0)
        .pb(px(4.0))
        .child(ui::semibold(title.to_string(), 14.0, p.text))
        .child(ui::info_icon(SharedString::from(format!("i-{title}")), p, detail))
}

/// A small semibold title inside a card.
fn sub_title(p: &Palette, title: &str) -> Div {
    ui::semibold(title.to_string(), 12.5, p.text2)
}

impl HeMiMizerApp {
    /// A click that changes the page of the ISO.
    fn iso_edit(cx: &Context<Self>, f: impl Fn(&mut IsoUi) + 'static) -> impl Fn(&ClickEvent, &mut Window, &mut App) + 'static {
        Self::with(cx, move |a| f(&mut a.iso))
    }

    /// A checkbox with an "i" that shows its detail.
    fn iso_check(
        &self,
        id: &str,
        on: bool,
        title: &str,
        detail: &str,
        click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Div {
        let p = self.p;
        row(26.0)
            .child(ui::checkbox(SharedString::from(format!("iso-{id}")), &p, on, title, click))
            .when(!detail.is_empty(), |d| {
                d.child(ui::info_icon(SharedString::from(format!("iso-i-{id}")), &p, detail))
            })
    }

    /// Checkboxes in `n` columns (filled column by column): (id, name, detail) – `list` holds the ids ticked.
    fn iso_columns(&self, n: usize, items: &[(&'static str, &str, &str)], list: List, cx: &mut Context<Self>) -> Div {
        let mut cols = div().w_full().flex().flex_row().gap(px(12.0));
        if items.is_empty() {
            return cols;
        }
        let per = items.len().div_ceil(n);
        for chunk in items.chunks(per) {
            let mut col = div().flex_1().min_w_0().flex().flex_col().gap(px(4.0));
            for (id, name, detail) in chunk {
                let id: &'static str = id;
                let on = list.of(&self.iso).iter().any(|x| x == id);
                col = col.child(self.iso_check(
                    id,
                    on,
                    name,
                    detail,
                    Self::iso_edit(cx, move |s| flip(list.of_mut(s), id, !on)),
                ));
            }
            cols = cols.child(col);
        }
        for _ in items.chunks(per).count()..n {
            cols = cols.child(div().flex_1());
        }
        cols
    }

    pub(super) fn iso_page(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let p = self.p;
        let state = self.iso.state.lock().unwrap().clone();
        let running = matches!(&state, Some((_, None)));
        let mut out = div().flex().flex_col().gap(px(6.0));
        // the state stays on top of the page (with its progress), the choices below it
        if let Some((now, r)) = &state {
            out = out.child(match r {
                None => {
                    let busy = iso::cancelled();
                    card(&p).child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(6.0))
                            .child(row(24.0).child(ui::spinner(&p, 16.0)).child(text(now.clone(), 14.0, p.text)))
                            .when_some(iso::percent(now.as_bytes()), |d, pc| d.child(ui::progress(&p, pc / 100.0)))
                            .child(
                                row(32.0)
                                    .child(
                                        text(
                                            "It takes 20–60 minutes. The PC can be used meanwhile; do not close HeMiMizer.",
                                            12.0,
                                            p.text3,
                                        )
                                        .flex_1(),
                                    )
                                    .child(
                                        Btn::new("iso-cancel", if busy { "Cancelling…" } else { "Cancel" })
                                            .enabled(!busy)
                                            .render(&p, Self::on(cx, Action::IsoCancel)),
                                    ),
                            ),
                    )
                }
                Some(Ok(t)) => info_bar(
                    &p,
                    Tone::Success,
                    &format!("Done: {t}. Make a USB stick from it on the first page."),
                    None,
                ),
                Some(Err(e)) if e == iso::CANCELLED => info_bar(&p, Tone::Caution, e, None),
                Some(Err(e)) => info_bar(&p, Tone::Critical, &format!("Not made: {e}"), None),
            });
            out = out.child(div().h(px(6.0)));
        }
        self.iso.read_editions();
        // the regions and time zones of the answer file: the same lists as the USB page
        self.usb.load_lists();
        let lists = self.usb.lists.lock().unwrap().clone();
        if self.iso.culture.is_empty()
            && let Some((_, _, here)) = &lists
        {
            self.iso.culture = here.culture.clone();
            self.iso.time_zone = here.time_zone.clone();
        }
        // a path chosen elsewhere (Browse, the download page): shown in its field
        for (key, value) in [
            ("iso_iso", self.iso.iso.clone()),
            ("iso_installers", self.iso.installers.clone()),
            ("iso_drivers", self.iso.drivers.clone()),
        ] {
            if let Some(f) = self.fields.get(key)
                && f.read(cx).value() != value
            {
                self.put_field(key, &value, window, cx);
            }
        }
        let form = self.iso_form(window, cx, lists.as_ref());
        out.child(super::dl_page::disabled_while(running, form))
    }

    fn iso_form(&mut self, window: &mut Window, cx: &mut Context<Self>, lists: Option<&RegionLists>) -> Div {
        let p = self.p;
        let iso_path = self.iso.iso.clone();
        let iso_row = self.path_row("iso_iso", &iso_path, "The Windows 11 .iso", Action::IsoBrowse, window, cx);
        let mut out = div()
            .flex()
            .flex_col()
            .gap(px(6.0))
            .child(section(&p, "Windows 11 ISO"))
            .child(
                card(&p).child(
                    div().flex().flex_col().gap(px(4.0)).child(iso_row).child(
                        row(32.0).child(text("No ISO yet?", 12.0, p.text3)).child(
                            Btn::new("iso-download", "Download Windows")
                                .icon(glyph::DOWNLOAD)
                                .subtle()
                                .render(&p, Self::on(cx, Action::DlOpen)),
                        ),
                    ),
                ),
            )
            .child(div().h(px(4.0)));
        let eds = self.iso.editions.lock().unwrap().clone();
        if !self.iso.iso.trim().is_empty() {
            let body = match &eds {
                None => row(24.0).child(ui::spinner(&p, 14.0)).child(text("Reading the ISO…", 13.0, p.text2)),
                Some(Err(e)) => div().child(text(e.clone(), 13.0, p.critical)),
                Some(Ok(v)) => {
                    if self.iso.picked.is_empty()
                        && let Some((i, _)) = v.iter().find(|(_, n)| n.ends_with(" Pro")).or(v.first())
                    {
                        self.iso.picked.push(*i);
                    }
                    let mut list = div().flex().flex_col().gap(px(4.0));
                    for (i, n) in v {
                        let (i, on) = (*i, self.iso.picked.contains(i));
                        list = list.child(ui::checkbox(
                            ("iso-edition", i as usize),
                            &p,
                            on,
                            n,
                            Self::iso_edit(cx, move |s| {
                                s.picked.retain(|x| *x != i);
                                if !on {
                                    s.picked.push(i);
                                }
                            }),
                        ));
                    }
                    list.child(
                        row(24.0).child(text("More editions = Setup asks which one", 11.5, p.text3)).child(
                            ui::info_icon(
                                "iso-editions-i",
                                &p,
                                "Windows Setup asks which edition to install. Each one adds some time, little size.",
                            ),
                        ),
                    )
                }
            };
            out = out.child(section(&p, "Editions")).child(card(&p).child(body)).child(div().h(px(4.0)));
        }
        let custom = self.iso.custom;
        out = out.child(section(&p, "What changes")).child(
            card(&p).child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(4.0))
                    .child(
                        row(28.0)
                            .child(ui::radio("iso-easy", &p, !custom, "Easy – recommended", Self::iso_edit(cx, |s| s.custom = false)))
                            .child(ui::info_icon("iso-easy-i", &p, EASY_TEXT)),
                    )
                    .child(ui::radio(
                        "iso-custom",
                        &p,
                        custom,
                        "Custom – choose yourself",
                        Self::iso_edit(cx, |s| s.custom = true),
                    )),
            ),
        );
        if custom {
            let mut settings = div().flex().flex_col().gap(px(4.0));
            for item in iso::SETTINGS {
                let (id, on) = (item.id, self.iso.chosen.iter().any(|c| c == item.id));
                settings = settings.child(self.iso_check(
                    id,
                    on,
                    item.title,
                    item.detail,
                    Self::iso_edit(cx, move |s| flip(&mut s.chosen, id, !on)),
                ));
            }
            let s = &self.iso;
            let (classic, local, region_on, no_privacy) = (s.classic_setup, s.local, s.region_on, s.no_privacy);
            let bad_user = local && !crate::usb::valid_user(&s.user);
            let user = s.user.clone();
            let user_field = self.field("iso_user", &user, "", false, local, window, cx);
            let mut install = div()
                .flex()
                .flex_col()
                .gap(px(6.0))
                .child(self.iso_check(
                    "classic",
                    classic,
                    "Previous Windows Setup",
                    "The simpler setup of Windows 10 instead of the new one of Windows 11 24H2; the license page is skipped.",
                    Self::iso_edit(cx, |s| s.classic_setup = !s.classic_setup),
                ))
                .child(
                    row(32.0)
                        .child(ui::checkbox("iso-local", &p, local, "A local account named", Self::iso_edit(cx, |s| s.local = !s.local)))
                        .child(user_field.w(px(160.0)).flex_none())
                        .child(ui::info_icon(
                            "iso-local-i",
                            &p,
                            "Made without a password and without the account questions – set a password later in Settings.",
                        )),
                );
            if bad_user {
                install = install.child(text("This name cannot be used.", 12.0, p.critical));
            }
            install = install.child(ui::checkbox(
                "iso-region",
                &p,
                region_on,
                "Region and time zone",
                Self::iso_edit(cx, |s| s.region_on = !s.region_on),
            ));
            if region_on {
                match lists {
                    None => {
                        install = install.child(
                            row(24.0)
                                .pl(px(28.0))
                                .child(ui::spinner(&p, 12.0))
                                .child(text("Reading the Windows regions…", 12.0, p.text3)),
                        )
                    }
                    Some((cultures, zones, _)) => {
                        let names: Vec<&str> = cultures.iter().map(|(_, e)| e.as_str()).collect();
                        let now = cultures.iter().position(|(n, _)| *n == self.iso.culture).unwrap_or(0);
                        let ids: Vec<String> = cultures.iter().map(|(n, _)| n.clone()).collect();
                        let region_dd = self.dropdown("iso-culture", now, &names, 300.0, cx, move |i| {
                            let id = ids.get(i).cloned().unwrap_or_default();
                            Action::Edit(Rc::new(move |a: &mut HeMiMizerApp| a.iso.culture = id.clone()))
                        });
                        let names: Vec<&str> = zones.iter().map(|(_, d)| d.as_str()).collect();
                        let now = zones.iter().position(|(id, _)| *id == self.iso.time_zone).unwrap_or(0);
                        let ids: Vec<String> = zones.iter().map(|(id, _)| id.clone()).collect();
                        let zone_dd = self.dropdown("iso-zone", now, &names, 300.0, cx, move |i| {
                            let id = ids.get(i).cloned().unwrap_or_default();
                            Action::Edit(Rc::new(move |a: &mut HeMiMizerApp| a.iso.time_zone = id.clone()))
                        });
                        install = install
                            .child(
                                row(36.0).pl(px(28.0)).child(region_dd).child(ui::info_icon(
                                    "iso-region-i",
                                    &p,
                                    "The keyboard and the formats of the region; the Windows language is the one in the ISO.",
                                )),
                            )
                            .child(row(36.0).pl(px(28.0)).child(zone_dd));
                    }
                }
            }
            install = install.child(ui::checkbox(
                "iso-privacy",
                &p,
                no_privacy,
                "No privacy questions (least data collection)",
                Self::iso_edit(cx, |s| s.no_privacy = !s.no_privacy),
            ));
            // the apps removed: all, the recommended ones or none, then each in two columns
            let mut apps = div().flex().flex_col().gap(px(4.0)).child(
                row(32.0)
                    .child(Btn::new("iso-apps-all", "All").subtle().render(
                        &p,
                        Self::iso_edit(cx, |s| s.apps = iso::APPS.iter().map(|a| a.id.to_string()).collect()),
                    ))
                    .child(
                        Btn::new("iso-apps-default", "Recommended")
                            .subtle()
                            .render(&p, Self::iso_edit(cx, |s| s.apps = iso::default_apps())),
                    )
                    .child(Btn::new("iso-apps-none", "None").subtle().render(&p, Self::iso_edit(cx, |s| s.apps.clear()))),
            );
            let items: Vec<(&'static str, &str, &str)> = iso::APPS.iter().map(|a| (a.id, a.name, "")).collect();
            apps = apps.child(self.iso_columns(2, &items, List::Apps, cx));
            let names: Vec<&str> = COMPRESS.iter().map(|(_, n)| *n).collect();
            let now = COMPRESS.iter().position(|(c, _)| *c == self.iso.compress).unwrap_or(0);
            let compress = self.dropdown("iso-compress", now, &names, 320.0, cx, |i| {
                let c = COMPRESS[i.min(COMPRESS.len() - 1)].0;
                Action::Edit(Rc::new(move |a: &mut HeMiMizerApp| a.iso.compress = c))
            });
            let deep = self.iso.deep_clean;
            out = out
                .child(div().h(px(2.0)))
                .child(section(&p, "Settings"))
                .child(card(&p).child(settings))
                .child(div().h(px(2.0)))
                .child(section_i(
                    &p,
                    "Installation",
                    "Written into autounattend.xml at the root of the ISO, as Rufus does on a stick.",
                ))
                .child(card(&p).child(install))
                .child(div().h(px(2.0)))
                .child(section_i(
                    &p,
                    "Remove apps",
                    "Microsoft Store, Windows Security, App Installer and the libraries apps need always stay.",
                ))
                .child(card(&p).child(apps))
                .child(div().h(px(2.0)))
                .child(section(&p, "Size"))
                .child(
                    card(&p).child(
                        div().flex().flex_col().gap(px(6.0)).child(row(36.0).child(compress)).child(self.iso_check(
                            "deep",
                            deep,
                            "Clean the image",
                            "Smaller, adds about 15 minutes.",
                            Self::iso_edit(cx, |s| s.deep_clean = !s.deep_clean),
                        )),
                    ),
                );
        }
        // ---- apps built into the ISO
        let mut apps = div().flex().flex_col().gap(px(4.0));
        for (k, cat) in crate::iso_apps::CATEGORIES.iter().enumerate() {
            if k > 0 {
                apps = apps.child(div().h(px(4.0)));
            }
            let items: Vec<(&'static str, &str, &str)> = crate::iso_apps::POPULAR
                .iter()
                .filter(|a| a.2 == *cat)
                .map(|a| (a.0, a.1, ""))
                .collect();
            apps = apps.child(sub_title(&p, cat)).child(self.iso_columns(3, &items, List::Popular, cx));
        }
        let winget = self.iso.winget.clone();
        let winget_field = self.field("iso_winget", &winget, "Empty = none", false, true, window, cx);
        let bad = self.iso.bad_winget();
        let installers = self.iso.installers.clone();
        let installers_row = self.path_row("iso_installers", &installers, "Empty = none", Action::IsoInstallers, window, cx);
        let add_me = self.iso.add_hemimizer;
        apps = apps
            .child(div().h(px(6.0)))
            .child(text("Other apps from winget (ids, e.g. Spotify.Spotify Discord.Discord)", 13.0, p.text))
            .child(winget_field)
            .when(!bad.is_empty(), |d| {
                d.child(text(format!("Not a winget id: {}", bad.join(", ")), 12.0, p.critical))
            })
            .child(div().h(px(6.0)))
            .child(row(24.0).child(text("Your installers", 13.0, p.text)).child(ui::info_icon(
                "iso-installers-i",
                &p,
                "A folder with .msi files, or .exe made with Inno Setup, NSIS or WiX.",
            )))
            .child(installers_row)
            .child(div().h(px(6.0)))
            .child(ui::checkbox(
                "iso-add-me",
                &p,
                add_me,
                "HeMiMizer on the desktop of the new Windows",
                Self::iso_edit(cx, |s| s.add_hemimizer = !s.add_hemimizer),
            ));
        // ---- drivers
        let drivers_cols = self.iso_columns(2, crate::iso_apps::DRIVERS, List::Drivers, cx);
        let drivers = self.iso.drivers.clone();
        let drivers_row = self.path_row("iso_drivers", &drivers, "Empty = none", Action::IsoDrivers, window, cx);
        // ---- apps of PC makers and devices
        let mut vendor = div().flex().flex_col().gap(px(4.0));
        for (title, device) in [
            ("Notebooks, PCs and motherboards – updates and settings", false),
            ("Mice, keyboards, headsets and other devices", true),
        ] {
            let items: Vec<(&'static str, &str, &str)> = crate::iso_apps::VENDOR
                .iter()
                .filter(|v| crate::iso_apps::for_device(v.3) == device)
                .map(|v| (v.0, v.1, v.2))
                .collect();
            vendor = vendor
                .child(sub_title(&p, title))
                .child(self.iso_columns(2, &items, List::Vendor, cx))
                .child(div().h(px(4.0)));
        }
        let out_path = self.iso.out.clone();
        let out_field = self.field("iso_out", &out_path, "", false, true, window, cx);
        let space = match iso::space_problem(&self.iso.options()) {
            Some(problem) if self.iso.iso_path().is_file() => text(problem, 12.0, p.critical),
            _ => text("Needs about 25 GB free on the system disk while it works.", 12.0, p.text3),
        };
        out.child(div().h(px(2.0)))
            .child(section_i(
                &p,
                "Apps (optional)",
                "Downloaded now and built into the ISO, like on a new PC: Windows installs them quietly while it sets itself up – nothing is installed or clicked after the first sign-in.",
            ))
            .child(card(&p).child(apps))
            .child(div().h(px(2.0)))
            .child(section_i(
                &p,
                "Drivers (optional)",
                "Each goes in only on a PC with that hardware. NVIDIA, AMD and Intel graphics drivers are for x64 PCs.",
            ))
            .child(
                card(&p).child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(4.0))
                        .child(drivers_cols)
                        .child(div().h(px(6.0)))
                        .child(row(24.0).child(text("Other drivers", 13.0, p.text)).child(ui::info_icon(
                            "iso-drivers-i",
                            &p,
                            "A folder with .inf files (network, storage…).",
                        )))
                        .child(drivers_row),
                ),
            )
            .child(div().h(px(2.0)))
            .child(section_i(&p, "Apps of PC makers and devices (optional)", VENDOR_TEXT))
            .child(card(&p).child(vendor))
            .child(div().h(px(4.0)))
            .child(section(&p, "Save as"))
            .child(card(&p).child(out_field))
            .child(space)
    }
}
