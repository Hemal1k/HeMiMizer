//! The page "Download Windows": the ISO of Windows 11 or 10 in the language chosen (msiso.rs).

use super::{Action, HeMiMizerApp, wake};
use crate::msiso::{self, Arch, Language, Product, Session};
use crate::theme::glyph;
use crate::ui::{self, Btn, Tone, card, info_bar, row, section, text};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use std::sync::{Arc, Mutex};

/// The languages of a product, with the session they came in (needed for the link).
type Langs = Result<(Arc<Session>, Vec<Language>), String>;

#[derive(Default)]
pub struct DlUi {
    pub product: Option<Product>,
    /// the processor: Windows 11 x64 / Arm64, Windows 10 64-bit / 32-bit
    pub arch: Option<Arch>,
    /// the languages of the product chosen: None = not yet, Some(None) = reading
    pub langs: Arc<Mutex<Option<Option<Langs>>>>,
    pub lang: String,
    pub folder: String,
    /// (bytes done, total, None while it runs / the result: the ISO)
    pub state: Arc<Mutex<Option<Progress>>>,
}

/// (bytes done, total, None while it runs / the result: the ISO)
pub type Progress = (u64, u64, Option<Result<std::path::PathBuf, String>>);

impl DlUi {
    pub fn new() -> DlUi {
        let folder = crate::sys::known_folder(&windows_sys::Win32::UI::Shell::FOLDERID_Downloads)
            .unwrap_or_else(crate::sys::profile);
        DlUi {
            folder: folder.display().to_string(),
            ..Default::default()
        }
    }

    pub fn running(&self) -> bool {
        self.state
            .lock()
            .unwrap()
            .as_ref()
            .is_some_and(|s| s.2.is_none())
    }

    pub fn ready(&self) -> bool {
        !self.running()
            && !self.lang.is_empty()
            && std::path::Path::new(self.folder.trim()).is_dir()
            && matches!(*self.langs.lock().unwrap(), Some(Some(Ok(_))))
    }

    /// A text field of the page changed.
    pub fn set_field(&mut self, key: &str, v: String) {
        if key == "dl_folder" {
            self.folder = v;
        }
    }

    /// Windows and its processor chosen: the languages of that product from Microsoft, in the background (Windows 11
    /// Arm64 is a product of its own; Windows 10 32-bit is another link of the same one).
    pub fn choose(&mut self, p: Product, arch: Arch) {
        self.arch = Some(arch);
        if self.product == Some(p) {
            return;
        }
        self.product = Some(p);
        self.lang.clear();
        *self.langs.lock().unwrap() = Some(None);
        let slot = self.langs.clone();
        std::thread::spawn(move || {
            let r = msiso::start(p).and_then(|s| msiso::languages(&s).map(|l| (Arc::new(s), l)));
            *slot.lock().unwrap() = Some(Some(r));
            wake();
        });
    }

    /// The download, in the background.
    pub fn start(&mut self) {
        let Some(Some(Ok((session, langs)))) = self.langs.lock().unwrap().clone() else {
            return;
        };
        let Some(lang) = langs.iter().find(|l| l.sku == self.lang).cloned() else {
            return;
        };
        let arch = self.arch.unwrap_or(Arch::X64);
        let folder = std::path::PathBuf::from(self.folder.trim());
        *self.state.lock().unwrap() = Some((0, 0, None));
        let state = self.state.clone();
        std::thread::spawn(move || {
            let r = msiso::link(&session, &lang, arch).and_then(|(url, file)| {
                let dest = folder.join(&file);
                let progress = |done: u64, total: u64| {
                    *state.lock().unwrap() = Some((done, total, None));
                    wake();
                };
                msiso::download(&url, &dest, &progress).map(|()| dest)
            });
            crate::sys::log(&format!("download Windows: {r:?}"));
            let (d, t) = state
                .lock()
                .unwrap()
                .as_ref()
                .map(|s| (s.0, s.1))
                .unwrap_or((0, 0));
            *state.lock().unwrap() = Some((d, t, Some(r)));
            wake();
        });
    }
}

impl HeMiMizerApp {
    pub(super) fn dl_page(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let p = self.p;
        let state = self.dl.state.lock().unwrap().clone();
        let running = matches!(&state, Some((_, _, None)));
        let mut out = div().flex().flex_col().gap(px(6.0));
        // the page stays as it is; its state (with the progress) is on top
        if let Some((done, total, r)) = &state {
            out = out.child(match r {
                None => {
                    let label = if *total > 0 {
                        format!(
                            "Downloading – {:.1} of {:.1} GB ({}%)",
                            *done as f64 / 1e9,
                            *total as f64 / 1e9,
                            done * 100 / (*total).max(1)
                        )
                    } else {
                        "Getting the download link…".to_string()
                    };
                    card(&p).child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(6.0))
                            .child(row(24.0).child(ui::spinner(&p, 16.0)).child(text(label, 14.0, p.text)))
                            .when(*total > 0, |d| d.child(ui::progress(&p, *done as f32 / *total as f32)))
                            .child(
                                row(32.0)
                                    .child(
                                        text("You can stop it and go on later from where it stopped.", 12.0, p.text3)
                                            .flex_1(),
                                    )
                                    .child(Btn::new("dl-stop", "Stop").render(&p, Self::on(cx, Action::DlStop))),
                            ),
                    )
                }
                Some(Ok(iso)) => div()
                    .flex()
                    .flex_col()
                    .gap(px(8.0))
                    .child(info_bar(&p, Tone::Success, &format!("Downloaded: {}", iso.display()), None))
                    .child(
                        row(32.0)
                            .child(
                                Btn::new("dl-to-usb", "Make a USB stick from it")
                                    .icon(glyph::USB)
                                    .accent()
                                    .render(&p, Self::on(cx, Action::DlToUsb(iso.display().to_string()))),
                            )
                            .child(
                                Btn::new("dl-to-iso", "Make a custom ISO from it")
                                    .icon(glyph::DISC)
                                    .render(&p, Self::on(cx, Action::DlToIso(iso.display().to_string()))),
                            ),
                    ),
                Some(Err(e)) if e == msiso::STOPPED_TEXT => info_bar(&p, Tone::Caution, e, None),
                Some(Err(e)) => info_bar(&p, Tone::Critical, &format!("Not downloaded: {e}"), None),
            });
            out = out.child(div().h(px(8.0)));
        }
        let form = self.dl_form(window, cx);
        out.child(disabled_while(running, form))
    }

    fn dl_form(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let p = self.p;
        // Windows, and next to it the processor (x64 the first, the one most PCs have)
        let (product, arch) = (self.dl.product, self.dl.arch);
        let win11 = matches!(product, Some(Product::Windows11 | Product::Windows11Arm));
        let win10 = product == Some(Product::Windows10);
        type Choice = (&'static str, Product, Arch);
        let choices: [(&str, bool, [Choice; 2]); 2] = [
            (
                "Windows 11",
                win11,
                [
                    ("x64", Product::Windows11, Arch::X64),
                    ("Arm64", Product::Windows11Arm, Arch::Arm64),
                ],
            ),
            (
                "Windows 10",
                win10,
                [
                    ("64-bit", Product::Windows10, Arch::X64),
                    ("32-bit", Product::Windows10, Arch::X86),
                ],
            ),
        ];
        let mut win = div().flex().flex_col().gap(px(4.0));
        for (k, (name, on, archs)) in choices.into_iter().enumerate() {
            let (_, prod0, arch0) = archs[0];
            let mut line = row(28.0).child(ui::radio(
                ("dl-win", k),
                &p,
                on,
                name,
                Self::on(cx, Action::DlChoose(prod0, arch0)),
            ));
            if on {
                line = line.child(div().w(px(16.0)));
                for (j, (label, prod, a)) in archs.into_iter().enumerate() {
                    line = line.child(ui::radio(
                        ("dl-arch", k * 2 + j),
                        &p,
                        product == Some(prod) && arch == Some(a),
                        label,
                        Self::on(cx, Action::DlChoose(prod, a)),
                    ));
                }
            }
            win = win.child(line);
        }
        let mut out = div()
            .flex()
            .flex_col()
            .gap(px(6.0))
            .child(section(&p, "Windows"))
            .child(card(&p).child(win.child(text("The ISO straight from Microsoft.", 11.5, p.text3))));
        if product.is_some() {
            out = out.child(div().h(px(4.0))).child(section(&p, "Language"));
            let langs = self.dl.langs.lock().unwrap().clone();
            out = out.child(card(&p).child(match &langs {
                Some(None) | None => row(28.0)
                    .child(ui::spinner(&p, 14.0))
                    .child(text("Getting the languages…", 13.0, p.text2)),
                Some(Some(Err(e))) => div().child(text(e.clone(), 13.0, p.critical)),
                Some(Some(Ok((_, list)))) => {
                    // "Choose…" first until a language is chosen; a typed letter jumps to the languages with it
                    let mut names: Vec<&str> = list.iter().map(|l| l.name.as_str()).collect();
                    let now = list.iter().position(|l| l.sku == self.dl.lang);
                    let offset = usize::from(now.is_none());
                    if now.is_none() {
                        names.insert(0, "Choose…");
                    }
                    let skus: Vec<String> = list.iter().map(|l| l.sku.clone()).collect();
                    row(36.0).child(self.dropdown("dl-lang", now.unwrap_or(0), &names, 260.0, cx, move |i| {
                        match i.checked_sub(offset).and_then(|i| skus.get(i)) {
                            Some(s) => Action::DlLang(s.clone()),
                            None => Action::Dropdown(None),
                        }
                    }))
                }
            }));
            let folder = self.dl.folder.clone();
            let path = self.path_row("dl_folder", &folder, "Folder", Action::DlBrowse, window, cx);
            out = out.child(div().h(px(4.0))).child(section(&p, "Save to")).child(
                card(&p).child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(4.0))
                        .child(path)
                        .child(text("About 6–9 GB.", 11.5, p.text3)),
                ),
            );
        }
        out
    }
}

/// A part of a page that cannot be changed while something runs: dimmed, clicks do not reach it.
pub fn disabled_while(on: bool, part: Div) -> Div {
    div()
        .relative()
        .child(part.when(on, |d| d.opacity(0.5)))
        .when(on, |d| {
            d.child(
                div()
                    .id("disabled")
                    .absolute()
                    .top_0()
                    .left_0()
                    .size_full()
                    .occlude(),
            )
        })
}
