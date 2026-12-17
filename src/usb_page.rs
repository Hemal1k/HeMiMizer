//! The page "Make a Windows USB stick" of the window (the work is in usb.rs).

use super::{Action, HeMiMizerApp, wake};
use crate::theme::glyph;
use crate::ui::{self, Btn, Tone, card, info_bar, row, section, text};
use crate::usb::{self, Region, UsbDisk};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use std::sync::{Arc, Mutex};

pub type Shared<T> = Arc<Mutex<Option<T>>>;
/// (countries / regions, time zones, the region of this PC)
pub type RegionLists = (Vec<(String, String)>, Vec<(String, String)>, Region);

/// What the page keeps: the choices, and the work while it runs.
#[derive(Default)]
pub struct UsbUi {
    pub disks: Vec<UsbDisk>,
    pub disk: Option<u32>,
    pub iso: String,
    /// the ISO whose label is the name already (a newly chosen one gives its label)
    label_for: String,
    pub gpt: bool,
    pub ntfs: bool,
    pub label: String,
    pub bypass_hw: bool,
    pub bypass_msa: bool,
    pub local: bool,
    pub user: String,
    pub region_on: bool,
    pub culture: String,
    pub time_zone: String,
    /// the countries / regions and time zones of Windows, read in the background
    pub lists: Shared<RegionLists>,
    pub no_privacy: bool,
    pub no_bitlocker: bool,
    pub classic_setup: bool,
    /// GPT + NTFS: the small BOOT partition without a drive letter
    pub hide_boot: bool,
    /// the question "everything on … is erased" is open
    pub asking: bool,
    /// None = not started; Some((what it does now, None while it runs / the result))
    pub state: Shared<(String, Option<Result<String, String>>)>,
}

impl UsbUi {
    pub fn new() -> UsbUi {
        // GPT with NTFS by default (big images fit), MBR with FAT32
        UsbUi {
            gpt: true,
            ntfs: true,
            label: "WINDOWS".into(),
            bypass_hw: true,
            bypass_msa: true,
            user: "user".into(),
            no_privacy: true,
            classic_setup: true,
            hide_boot: true,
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

    pub fn ready(&self) -> bool {
        self.disk
            .is_some_and(|d| self.disks.iter().any(|x| x.number == d))
            && std::path::Path::new(self.iso.trim().trim_matches('"')).is_file()
            && (!self.local || (!self.user.trim().is_empty() && usb::valid_user(&self.user)))
            && (!self.region_on || (!self.culture.is_empty() && !self.time_zone.is_empty()))
            && !self.running()
    }

    pub fn disk_label(&self) -> String {
        self.disks
            .iter()
            .find(|d| Some(d.number) == self.disk)
            .map(|d| d.label())
            .unwrap_or_default()
    }

    pub fn options(&self) -> usb::Options {
        usb::Options {
            disk: self.disk.unwrap_or(u32::MAX),
            iso: self.iso.trim().trim_matches('"').into(),
            gpt: self.gpt,
            ntfs: self.ntfs,
            label: self.label.clone(),
            bypass_hw: self.bypass_hw,
            bypass_msa: self.bypass_msa,
            local_user: if self.local {
                self.user.trim().to_string()
            } else {
                String::new()
            },
            region: self.region_on.then(|| Region {
                culture: self.culture.clone(),
                time_zone: self.time_zone.clone(),
            }),
            no_privacy: self.no_privacy,
            no_bitlocker: self.no_bitlocker,
            classic_setup: self.classic_setup,
            hide_boot: self.hide_boot,
        }
    }

    /// The lists of regions and time zones, once, in the background (PowerShell takes a moment).
    pub fn load_lists(&mut self) {
        if self.lists.lock().unwrap().is_some() || !self.culture.is_empty() {
            return;
        }
        self.culture = "…".into();
        let slot = self.lists.clone();
        std::thread::spawn(move || {
            let r = (usb::cultures(), usb::time_zones(), usb::this_pc());
            *slot.lock().unwrap() = Some(r);
            wake();
        });
    }

    /// A text field of the page changed.
    pub fn set_field(&mut self, key: &str, v: String) {
        match key {
            "usb_iso" => self.iso = v,
            "usb_label" => self.label = v.chars().take(32).collect(),
            "usb_user" => self.user = v.chars().take(20).collect(),
            _ => {}
        }
    }

    /// A newly chosen ISO names the stick by its label (true when it changed).
    fn label_from_iso(&mut self) -> bool {
        if self.iso == self.label_for {
            return false;
        }
        self.label_for = self.iso.clone();
        if let Some(l) = usb::iso_label(std::path::Path::new(self.iso.trim().trim_matches('"'))) {
            self.label = l;
            return true;
        }
        false
    }
}

impl HeMiMizerApp {
    pub(super) fn usb_page(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let p = self.p;
        let state = self.usb.state.lock().unwrap().clone();
        let mut out = div().flex().flex_col().gap(px(6.0));
        if let Some((now, r)) = &state {
            match r {
                None => {
                    return out
                        .child(row(28.0).child(ui::spinner(&p, 18.0)).child(text(now.clone(), 14.0, p.text)))
                        .child(text("Do not pull out the stick until it is done.", 12.0, p.text3));
                }
                Some(Ok(t)) => {
                    out = out.child(info_bar(
                        &p,
                        Tone::Success,
                        &format!(
                            "The stick is ready: {t}. Start the PC from it (the boot menu, often F12, F11 or F8)."
                        ),
                        None,
                    ))
                }
                Some(Err(e)) => out = out.child(info_bar(&p, Tone::Critical, &format!("Not made: {e}"), None)),
            };
            out = out.child(div().h(px(6.0)));
        }
        self.usb.load_lists();
        if self.usb.label_from_iso() {
            let label = self.usb.label.clone();
            self.put_field("usb_label", &label, window, cx);
        }
        // the ISO chosen elsewhere (Browse, the download page): shown in its field
        if let Some(f) = self.fields.get("usb_iso")
            && f.read(cx).value() != self.usb.iso
        {
            let iso = self.usb.iso.clone();
            self.put_field("usb_iso", &iso, window, cx);
        }
        let lists = self.usb.lists.lock().unwrap().clone();
        if self.usb.culture == "…"
            && let Some((_, _, here)) = &lists
        {
            self.usb.culture = here.culture.clone();
            self.usb.time_zone = here.time_zone.clone();
        }
        // ---- USB disk
        let mut disks = div().flex().flex_col().gap(px(4.0));
        if self.usb.disks.is_empty() {
            disks = disks.child(text(
                "No USB disk found – put one in (all on it will be erased).",
                13.0,
                p.text2,
            ));
        }
        for d in &self.usb.disks {
            let n = d.number;
            disks = disks.child(ui::radio(
                ("usb-disk", n as usize),
                &p,
                self.usb.disk == Some(n),
                &d.label(),
                Self::with(cx, move |a| a.usb.disk = Some(n)),
            ));
        }
        disks = disks.child(
            row(32.0).child(
                Btn::new("usb-refresh", "Look again")
                    .icon(glyph::SYNC)
                    .subtle()
                    .render(&p, Self::on(cx, Action::UsbRefresh)),
            ),
        );
        // ---- ISO
        let iso = self.usb.iso.clone();
        let iso_row = self.path_row("usb_iso", &iso, "The .iso of Windows 10 or 11", Action::UsbBrowse, window, cx);
        // ---- the stick
        let u = &self.usb;
        let shown = if u.ntfs {
            usb::ntfs_label(&u.label)
        } else {
            usb::fat_label(&u.label)
        };
        let label_shown = (shown != u.label).then(|| format!("as {shown}"));
        let (gpt, ntfs, hide_boot) = (u.gpt, u.ntfs, u.hide_boot);
        let label = u.label.clone();
        let label_field = self.field("usb_label", &label, "", false, true, window, cx);
        let mut stick = div()
            .flex()
            .flex_col()
            .gap(px(4.0))
            .child(
                row(30.0)
                    .gap(px(12.0))
                    .child(text("Partition scheme", 13.5, p.text))
                    // the file system follows the scheme (it can still be changed): NTFS with GPT, FAT32 with MBR
                    .child(ui::radio(
                        "usb-gpt",
                        &p,
                        gpt,
                        "GPT – UEFI",
                        Self::with(cx, |a| {
                            if !a.usb.gpt {
                                a.usb.gpt = true;
                                a.usb.ntfs = true;
                            }
                        }),
                    ))
                    .child(ui::radio(
                        "usb-mbr",
                        &p,
                        !gpt,
                        "MBR – BIOS or UEFI",
                        Self::with(cx, |a| {
                            if a.usb.gpt {
                                a.usb.gpt = false;
                                a.usb.ntfs = false;
                            }
                        }),
                    )),
            )
            .child(
                row(30.0)
                    .gap(px(12.0))
                    .child(text("File system", 13.5, p.text))
                    .child(ui::radio("usb-ntfs", &p, ntfs, "NTFS", Self::with(cx, |a| a.usb.ntfs = true)))
                    .child(ui::radio("usb-fat", &p, !ntfs, "FAT32", Self::with(cx, |a| a.usb.ntfs = false))),
            )
            .child(text(
                if ntfs {
                    "NTFS: an image of any size fits; a small FAT32 partition starts the PC."
                } else {
                    "FAT32: install.wim is split; an image with a file over 4 GB needs NTFS."
                },
                11.5,
                p.text3,
            ));
        if ntfs {
            let check = ui::checkbox(
                "usb-hide-boot",
                &p,
                hide_boot,
                "Hide the small BOOT partition (no drive letter)",
                Self::with(cx, |a| a.usb.hide_boot = !a.usb.hide_boot),
            );
            stick = stick.child(div().h(px(2.0)));
            stick = if gpt {
                stick.child(check)
            } else {
                stick.child(
                    div()
                        .id("usb-hide-boot-off")
                        .relative()
                        .opacity(0.5)
                        .child(check)
                        .child(div().id("usb-hide-block").absolute().top_0().left_0().size_full().occlude())
                        .tooltip(|window, cx| {
                            gpui_kit::component::tooltip::Tooltip::new(
                                "Only with GPT – an MBR stick shows both partitions.",
                            )
                            .build(window, cx)
                        }),
                )
            };
        }
        stick = stick.child(
            row(36.0)
                .gap(px(12.0))
                .child(text("Name", 13.5, p.text))
                .child(label_field.w(px(260.0)).flex_none())
                .when_some(label_shown, |d, s| d.child(text(s, 12.0, p.text3))),
        );
        // ---- the installation of Windows
        let u = &self.usb;
        let (local, region_on) = (u.local, u.region_on);
        let bad_user = local && !usb::valid_user(&u.user);
        let user = u.user.clone();
        let flags = [
            (u.bypass_hw, "No check for 4 GB RAM, Secure Boot and TPM 2.0"),
            (u.bypass_msa, "No Microsoft account required"),
        ];
        let (no_privacy, no_bitlocker, classic) = (u.no_privacy, u.no_bitlocker, u.classic_setup);
        let user_field = self.field("usb_user", &user, "", false, local, window, cx);
        let mut install = div().flex().flex_col().gap(px(6.0));
        install = install
            .child(ui::checkbox(
                "usb-hw",
                &p,
                flags[0].0,
                flags[0].1,
                Self::with(cx, |a| a.usb.bypass_hw = !a.usb.bypass_hw),
            ))
            .child(ui::checkbox(
                "usb-msa",
                &p,
                flags[1].0,
                flags[1].1,
                Self::with(cx, |a| a.usb.bypass_msa = !a.usb.bypass_msa),
            ))
            .child(
                row(32.0)
                    .child(ui::checkbox(
                        "usb-local",
                        &p,
                        local,
                        "A local account named",
                        Self::with(cx, |a| a.usb.local = !a.usb.local),
                    ))
                    .child(user_field.w(px(160.0)).flex_none()),
            );
        if bad_user {
            install = install.child(text("This name cannot be used.", 12.0, p.critical));
        }
        install = install.child(ui::checkbox(
            "usb-region",
            &p,
            region_on,
            "Region and time zone",
            Self::with(cx, |a| a.usb.region_on = !a.usb.region_on),
        ));
        if region_on {
            match &lists {
                None => {
                    install = install.child(
                        row(24.0)
                            .pl(px(28.0))
                            .child(ui::spinner(&p, 12.0))
                            .child(text("Reading the Windows regions…", 12.0, p.text3)),
                    );
                }
                Some((cultures, zones, _)) => {
                    let names: Vec<&str> = cultures.iter().map(|(_, e)| e.as_str()).collect();
                    let now = cultures.iter().position(|(n, _)| *n == self.usb.culture).unwrap_or(0);
                    let ids: Vec<String> = cultures.iter().map(|(n, _)| n.clone()).collect();
                    let region_dd = self.dropdown("usb-culture", now, &names, 300.0, cx, move |i| {
                        let id = ids.get(i).cloned().unwrap_or_default();
                        Action::Edit(std::rc::Rc::new(move |a: &mut HeMiMizerApp| a.usb.culture = id.clone()))
                    });
                    let names: Vec<&str> = zones.iter().map(|(_, d)| d.as_str()).collect();
                    let now = zones.iter().position(|(id, _)| *id == self.usb.time_zone).unwrap_or(0);
                    let ids: Vec<String> = zones.iter().map(|(id, _)| id.clone()).collect();
                    let zone_dd = self.dropdown("usb-zone", now, &names, 300.0, cx, move |i| {
                        let id = ids.get(i).cloned().unwrap_or_default();
                        Action::Edit(std::rc::Rc::new(move |a: &mut HeMiMizerApp| a.usb.time_zone = id.clone()))
                    });
                    install = install
                        .child(row(36.0).pl(px(28.0)).child(region_dd))
                        .child(row(36.0).pl(px(28.0)).child(zone_dd))
                        .child(div().pl(px(28.0)).child(text(
                            "The keyboard and the formats of the region; the Windows language is the one in the ISO.",
                            11.5,
                            p.text3,
                        )));
                }
            }
        }
        install = install
            .child(ui::checkbox(
                "usb-privacy",
                &p,
                no_privacy,
                "No data collection (the privacy questions are skipped)",
                Self::with(cx, |a| a.usb.no_privacy = !a.usb.no_privacy),
            ))
            .child(ui::checkbox(
                "usb-bitlocker",
                &p,
                no_bitlocker,
                "No automatic BitLocker encryption of the disk",
                Self::with(cx, |a| a.usb.no_bitlocker = !a.usb.no_bitlocker),
            ))
            .child(
                row(24.0)
                    .child(ui::checkbox(
                        "usb-classic",
                        &p,
                        classic,
                        "Previous Windows Setup",
                        Self::with(cx, |a| a.usb.classic_setup = !a.usb.classic_setup),
                    ))
                    .child(ui::info_icon(
                        "usb-classic-info",
                        &p,
                        "The simpler setup of Windows 10 instead of the new one of Windows 11 24H2; the license page is skipped.",
                    )),
            );
        out.child(section(&p, "USB disk"))
            .child(card(&p).child(disks))
            .child(div().h(px(4.0)))
            .child(section(&p, "Windows ISO"))
            .child(
                card(&p).child(
                    div().flex().flex_col().gap(px(4.0)).child(iso_row).child(
                        row(32.0).child(text("No ISO yet?", 12.0, p.text3)).child(
                            Btn::new("usb-download", "Download Windows")
                                .icon(glyph::DOWNLOAD)
                                .subtle()
                                .render(&p, Self::on(cx, Action::DlOpen)),
                        ),
                    ),
                ),
            )
            .child(div().h(px(4.0)))
            .child(section(&p, "The stick"))
            .child(card(&p).child(stick))
            .child(div().h(px(4.0)))
            .child(section(&p, "Installation of Windows"))
            .child(card(&p).child(install))
    }

    /// The question before the disk is wiped (over the window).
    pub(super) fn usb_erase_dialog(&self, cx: &mut Context<Self>) -> Option<Div> {
        if !self.usb.asking {
            return None;
        }
        let p = self.p;
        let label = self.usb.disk_label();
        Some(super::modal(
            &p,
            420.0,
            div()
                .flex()
                .flex_col()
                .gap(px(8.0))
                .child(
                    row(28.0)
                        .child(ui::glyph_el(glyph::WARNING, 20.0, p.caution))
                        .child(ui::semibold("Erase the USB disk?", 16.0, p.text)),
                )
                .child(text(
                    format!("Everything on {label} is erased, then the Windows stick is made."),
                    13.0,
                    p.text2,
                )),
            vec![
                Btn::new("usb-erase", "Erase and make")
                    .accent()
                    .render(&p, Self::on(cx, Action::UsbMake)),
                Btn::new("usb-erase-cancel", "Cancel").render(&p, Self::on(cx, Action::UsbCancel)),
            ],
        ))
    }
}
