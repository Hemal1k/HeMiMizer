// HeMiMizer – gets a freshly installed Windows ready: drivers, programs and the settings of the old PC.
//   HeMiMizer.exe            the window: back up this PC, set it up, the tools
//   HeMiMizer.exe --resume   continues after the restart (the scheduled task "HeMiMizer - continue")
//   HeMiMizer.exe --capture  saves the settings of this PC to the folder config next to the exe (no Wi-Fi passwords)
//   HeMiMizer.exe --check    shows the newest versions of the programs and drivers
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
// every unsafe block says why it is sound (audit 2026-11-24)
#![warn(clippy::undocumented_unsafe_blocks)]

mod app;
mod appdata;
mod backup;
mod catalog;
mod config;
mod crypto;
mod debloat;
mod downloads;
mod drivers;
mod hardware;
mod i18n;
mod install;
mod iso;
mod iso_apps;
mod look;
mod msiso;
mod options;
mod ownership;
mod plan;
mod printscreen;
mod programs;
mod selfupdate;
mod shortcuts;
mod steps;
mod sys;
mod theme;
mod tweaks;
mod usb;
mod ui;
mod windows;

use gpui_kit::*;
use i18n::tr;

/// A Windows message box (the release has no console).
fn message(title: &str, text: &str) {
    use windows_sys::Win32::UI::WindowsAndMessaging::{MB_ICONINFORMATION, MB_OK, MessageBoxW};
    let (t, m) = (sys::wide(title), sys::wide(text));
    // SAFETY: both strings end with a NUL and live until the call returns
    unsafe {
        MessageBoxW(
            std::ptr::null_mut(),
            m.as_ptr(),
            t.as_ptr(),
            MB_OK | MB_ICONINFORMATION,
        )
    };
    if cfg!(debug_assertions) {
        println!("{text}");
    }
}

fn report(rows: Vec<(String, Result<String, String>)>) -> String {
    rows.into_iter()
        .map(|(n, r)| match r {
            Ok(v) => format!("✓ {n}: {v}"),
            Err(e) => format!("✗ {n}: {e}"),
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// The release runs as administrator: started without the rights, it starts itself again through UAC with the same
/// arguments and ends (gpui brings its own manifest with asInvoker, so the manifest cannot ask for them). True when
/// this process is to end (the elevated one was started, or UAC was declined).
fn elevate(args: &[String]) -> bool {
    if cfg!(debug_assertions) || sys::elevated() {
        return false;
    }
    use windows_sys::Win32::UI::Shell::{SEE_MASK_NOASYNC, SHELLEXECUTEINFOW, ShellExecuteExW};
    use windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
    let Ok(exe) = std::env::current_exe() else {
        return false;
    };
    let mut quoted: Vec<String> = args.iter().map(|a| format!("\"{}\"", a.replace('"', ""))).collect();
    // the started copy does not ask again (Windows may start it without rights: UAC off, a standard account)
    quoted.push(RELAUNCHED.to_string());
    let (verb, file, params) = (
        sys::wide("runas"),
        sys::wide(&exe.display().to_string()),
        sys::wide(&quoted.join(" ")),
    );
    let dir = exe.parent().map(|d| sys::wide(&d.display().to_string()));
    // SAFETY: SHELLEXECUTEINFOW is plain data with its size set; the NUL-ended strings live until the call returns
    unsafe {
        let mut info: SHELLEXECUTEINFOW = std::mem::zeroed();
        info.cbSize = size_of::<SHELLEXECUTEINFOW>() as u32;
        info.fMask = SEE_MASK_NOASYNC;
        info.lpVerb = verb.as_ptr();
        info.lpFile = file.as_ptr();
        info.lpParameters = params.as_ptr();
        info.lpDirectory = dir.as_ref().map_or(std::ptr::null(), |d| d.as_ptr());
        info.nShow = SW_SHOWNORMAL;
        ShellExecuteExW(&mut info);
    }
    true
}

/// The last argument of the copy started with administrator rights.
const RELAUNCHED: &str = "--elevated";

fn main() {
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    let relaunched = args.last().is_some_and(|a| a == RELAUNCHED);
    if relaunched {
        args.pop();
    } else if elevate(&args) {
        return;
    }
    // a packed backup next to the exe: unpacked first (before the log makes the folder)
    backup::unpack_if_packed();
    config::tidy_up();
    sys::log_init();
    let build = sys::get_sz(
        sys::Root::Hklm,
        r"SOFTWARE\Microsoft\Windows NT\CurrentVersion",
        "CurrentBuild",
    )
    .unwrap_or_default();
    let display = sys::get_sz(
        sys::Root::Hklm,
        r"SOFTWARE\Microsoft\Windows NT\CurrentVersion",
        "DisplayVersion",
    )
    .unwrap_or_default();
    let product = sys::get_sz(
        sys::Root::Hklm,
        r"SOFTWARE\Microsoft\Windows NT\CurrentVersion",
        "ProductName",
    )
    .unwrap_or_default();
    // the name of the PC and of the user only in the log of a Debug build (the released one has no personal data)
    let who = if cfg!(debug_assertions) {
        format!(
            " | PC {} | user {}",
            sys::env("COMPUTERNAME", "?"),
            sys::env("USERNAME", "?")
        )
    } else {
        String::new()
    };
    sys::log(&format!(
        "======== HeMiMizer {} started {:?} | {product} {display} build {build} ({}){who} | exe {} | config {} (exists: {})",
        env!("CARGO_PKG_VERSION"),
        args,
        std::env::consts::ARCH,
        std::env::current_exe()
            .map(|e| e.display().to_string())
            .unwrap_or_default(),
        config::dir().display(),
        config::dir().exists()
    ));
    std::panic::set_hook(Box::new(|info| sys::log(&format!("PANIC: {info}"))));
    // what HeMiMizer runs as administrator lies only in its protected folder (%ProgramData%\HeMiMizer); without it
    // nothing is run (audit 2026-11-24)
    if let Err(e) = sys::protect_state_dir() {
        sys::log(&format!("protected folder: {e}"));
        message(
            "HeMiMizer",
            &format!(
                "{}\n\n{e}",
                tr(
                    "HeMiMizer cannot prepare its protected work folder. Delete the folder HeMiMizer in C:\\ProgramData and start HeMiMizer again.",
                    "HeMiMizer nemůže připravit svou chráněnou pracovní složku. Smaž složku HeMiMizer v C:\\ProgramData a spusť HeMiMizer znovu."
                )
            ),
        );
        return;
    }
    // the wizard needs to know the hardware: found out meanwhile
    hardware::detect_in_background();

    if args.iter().any(|a| a == "--check") {
        let mut text = report(steps::check_links());
        for l in drivers::local_installers() {
            text.push_str(&format!(
                "\n{}: {:?} {} ({})",
                tr("Next to the exe", "Vedle exe"),
                l.kind,
                l.path.display(),
                l.version
            ));
        }
        sys::tidy_state_dir();
        message(
            tr(
                "HeMiMizer – newest versions",
                "HeMiMizer – nejnovější verze",
            ),
            &text,
        );
        return;
    }
    if args.iter().any(|a| a == "--capture") {
        let text = report(config::capture());
        sys::tidy_state_dir();
        message(
            tr(
                "HeMiMizer – settings captured",
                "HeMiMizer – nastavení zachyceno",
            ),
            &text,
        );
        return;
    }
    // Debug builds only: the download links of Microsoft without the window (--test-msiso)
    if cfg!(debug_assertions) && args.first().map(String::as_str) == Some("--test-msiso") {
        use msiso::{Arch, Product};
        for (product, arch) in [
            (Product::Windows11, Arch::X64),
            (Product::Windows11Arm, Arch::Arm64),
            (Product::Windows10, Arch::X64),
            (Product::Windows10, Arch::X86),
        ] {
            let r = msiso::start(product).and_then(|s| {
                let langs = msiso::languages(&s)?;
                let cz = langs
                    .iter()
                    .find(|l| l.name == "Czech")
                    .cloned()
                    .ok_or("no Czech")?;
                let (url, file) = msiso::link(&s, &cz, arch)?;
                Ok(format!(
                    "{} languages; {file}; {} bytes",
                    langs.len(),
                    msiso::size(&url)
                ))
            });
            println!("{product:?} {arch:?}: {r:?}");
        }
        return;
    }
    // Debug builds only: download a Windows ISO without the window
    // (--test-download <win11|win11arm|win10|win10x86> <language, e.g. Czech> <folder> <out log>)
    if cfg!(debug_assertions)
        && args.first().map(String::as_str) == Some("--test-download")
        && args.len() >= 5
    {
        use msiso::{Arch, Product};
        let out = std::path::PathBuf::from(&args[4]);
        let log = |t: String| {
            let _ = std::fs::write(&out, t);
        };
        let (product, arch) = match args[1].as_str() {
            "win11arm" => (Product::Windows11Arm, Arch::Arm64),
            "win10" => (Product::Windows10, Arch::X64),
            "win10x86" => (Product::Windows10, Arch::X86),
            _ => (Product::Windows11, Arch::X64),
        };
        let r = msiso::start(product).and_then(|s| {
            let lang = msiso::languages(&s)?
                .into_iter()
                .find(|l| l.name == args[2])
                .ok_or("no such language")?;
            let (url, file) = msiso::link(&s, &lang, arch)?;
            let dest = std::path::Path::new(&args[3]).join(file);
            msiso::download(&url, &dest, &|d, t| {
                log(format!(
                    "{dest:?} {} of {} MB",
                    d / 1_000_000,
                    t / 1_000_000
                ))
            })?;
            Ok(dest)
        });
        log(format!("RESULT: {r:?}"));
        return;
    }
    // Debug builds only: make a smaller ISO without the window, the Pro edition
    // (--test-iso <iso> <out iso> <out log> [--apps id,id…] [--drivers id,id…] [--installers folder])
    if cfg!(debug_assertions)
        && args.first().map(String::as_str) == Some("--test-iso")
        && args.len() >= 4
    {
        let out = std::path::PathBuf::from(&args[3]);
        let lines = std::sync::Mutex::new(Vec::<String>::new());
        let log = |t: String| {
            let mut l = lines.lock().unwrap();
            l.push(t);
            let _ = std::fs::write(
                &out,
                l.join(
                    "
",
                ),
            );
        };
        let iso = std::path::PathBuf::from(&args[1]);
        let eds = iso::editions(&iso);
        log(format!("editions: {eds:?}"));
        let editions: Vec<(u32, String)> = eds
            .ok()
            .and_then(|v| v.into_iter().find(|(_, n)| n.ends_with(" Pro")))
            .into_iter()
            .collect();
        let list = |flag: &str| {
            args.iter()
                .position(|a| a == flag)
                .and_then(|i| args.get(i + 1))
                .map(|v| {
                    v.split([',', ' '])
                        .filter(|s| !s.is_empty())
                        .map(str::to_string)
                        .collect::<Vec<_>>()
                })
                .unwrap_or_default()
        };
        let o = iso::Options {
            iso,
            editions,
            out: args[2].clone().into(),
            easy: true,
            chosen: iso::easy(),
            add_hemimizer: true,
            deep_clean: true,
            winget: list("--apps"),
            driver_dl: list("--drivers"),
            installers: list("--installers").join(" "),
            ..Default::default()
        };
        log(format!(
            "apps {:?}, drivers {:?}, installers {:?}",
            o.winget, o.driver_dl, o.installers
        ));
        let r = iso::build(&o, &log);
        log(format!("RESULT: {r:?}"));
        return;
    }
    // Debug builds only: make a USB stick without the window (--test-usb <disk> <iso> <out file> [fat32]), for testing
    if cfg!(debug_assertions)
        && args.first().map(String::as_str) == Some("--test-usb")
        && args.len() >= 4
    {
        let o = usb::Options {
            disk: args[1].parse().unwrap_or(u32::MAX),
            iso: args[2].clone().into(),
            gpt: true,
            label: usb::iso_label(std::path::Path::new(&args[2]))
                .unwrap_or_else(|| "WIN11 TEST".into()),
            bypass_hw: true,
            bypass_msa: true,
            local_user: "user".into(),
            region: Some(usb::this_pc()),
            ntfs: args.get(4).is_none_or(|a| a != "fat32"),
            no_privacy: true,
            no_bitlocker: true,
            classic_setup: true,
            hide_boot: true,
        };
        let out = std::path::PathBuf::from(&args[3]);
        let lines = std::sync::Mutex::new(Vec::<String>::new());
        let log = |t: String| {
            let mut l = lines.lock().unwrap();
            if l.last() != Some(&t)
                && !(t.starts_with("Copying") && l.last().is_some_and(|x| x.starts_with("Copying")))
            {
                l.push(t);
            }
            let _ = std::fs::write(
                &out,
                l.join(
                    "
",
                ),
            );
        };
        let r = usb::make(&o, &log);
        log(format!("RESULT: {r:?}"));
        return;
    }
    if cfg!(debug_assertions) && args.iter().any(|a| a == "--test-remove") {
        steps::remove_myself();
        return;
    }
    // the exe the last own update replaced
    selfupdate::remove_old();
    let mode = if args.iter().any(|a| a == "--resume") && !steps::pending_resume().is_empty() {
        app::Mode::Resume
    } else {
        app::Mode::Normal
    };

    // Print Screen in the window of HeMiMizer (as administrator Windows does not pass it to the screen capture)
    printscreen::watch();
    gpui_kit::application()
        .with_assets(gpui_kit::assets::Assets)
        .run(move |cx| {
            gpui_kit::init(cx);
            use gpui_kit::component::theme::{Theme, ThemeRegistry};
            // the colors of the components (tooltips, scroll bars): HeMi Light / HeMi Dark, the window itself over Mica
            if ThemeRegistry::global_mut(cx)
                .load_themes_from_str(include_str!("../assets/hemi-theme.json"))
                .is_ok()
            {
                let themes = ThemeRegistry::global(cx).themes();
                if let (Some(light), Some(dark)) =
                    (themes.get("HeMi Light"), themes.get("HeMi Dark"))
                {
                    let (light, dark) = (light.clone(), dark.clone());
                    Theme::update(cx, |t| {
                        t.light_theme = light;
                        t.dark_theme = dark;
                    });
                }
            }
            app::bind_keys(cx);
            let options = WindowOptions {
                // Mica on Windows 11 22H2 and newer; older Windows: the plain color of the window (app.rs)
                window_background: if theme::mica() {
                    WindowBackgroundAppearance::MicaBackdrop
                } else {
                    WindowBackgroundAppearance::Opaque
                },
                window_bounds: Some(WindowBounds::Windowed(Bounds::centered(
                    None,
                    size(px(840.0), px(700.0)),
                    cx,
                ))),
                window_min_size: Some(size(px(600.0), px(480.0))),
                titlebar: Some(TitlebarOptions {
                    title: Some("HeMiMizer".into()),
                    ..Default::default()
                }),
                app_id: Some("HeMiMizer".into()),
                ..Default::default()
            };
            gpui_kit::open_window(options, cx, move |window, cx| {
                cx.new(|cx| app::HeMiMizerApp::new(mode, window, cx))
            })
            .detach();
        });
    // the protected folder does not stay when nothing is in it (nothing of HeMiMizer stays on the PC)
    sys::tidy_state_dir();
}
