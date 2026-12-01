//! The apps and drivers built into a custom ISO, the way the ISO of a PC maker has them: everything is downloaded while
//! the ISO is made and installed quietly while Windows sets itself up – nothing is downloaded or clicked through after it.
//! The script is started three ways, the first one that comes runs it (it removes itself, so it never runs twice):
//! 1. Windows\Panther\unattend.xml of the image (the specialize pass, RunSynchronous, as SYSTEM) – it works with an OEM
//!    product key ("can be used with OEM product keys", Microsoft), which notebooks with Windows from their maker have in
//!    the firmware;
//! 2. SetupComplete.cmd (as SYSTEM, at the end of the setup) – for when an autounattend.xml of the setup media (Rufus…)
//!    replaced that unattend.xml; Windows skips it with an OEM key ("disabled when using OEM product keys");
//! 3. the autounattend.xml of a USB stick made by HeMiMizer runs it in its specialize pass too (usb.rs).
//!
//! - winget packages: `winget download` gives the installer and its manifest (the type of the installer and its quiet
//!   switches); app packages (MSIX) are provisioned into the image straight away.
//! - the installers of a folder: MSI, Inno Setup, NSIS and WiX bundles are told apart by their content; other .exe files
//!   have no known quiet switches and are refused.
//! - drivers: NVIDIA GeForce (NVIDIA's driver lookup), AMD Radeon and AMD chipset (amd.com); each is installed only when
//!   the PC has that hardware. intel.com refuses programs (403, also downloadmirror.intel.com), so the Intel graphics
//!   driver comes from Microsoft's Update Catalog (the same package Windows Update gives, signed, its SHA-1 in its name)
//!   and goes into the driver store of the image – Windows takes it by itself on a PC with that hardware; Intel Driver &
//!   Support Assistant (winget) is there for the other Intel drivers.
//! - apps winget has an outdated copy of (its hash check fails: MSI Center) come straight from their maker, checked by
//!   the name of their signature ([`DIRECT`]).
//! - not possible: the apps only in the Microsoft Store (Lenovo Vantage, MyASUS, Dell SupportAssist) – its delivery
//!   service wants a signed-in device (checked 2026-11-28); Windows Update brings them on that hardware by itself (the
//!   device app of Lenovo's and ASUS's system drivers). GIGABYTE's site refuses programs (403), Razer Synapse has no
//!   quiet installation.

use crate::sys;
use std::path::{Path, PathBuf};

/// The groups of [`POPULAR`], in the order shown.
pub const CATEGORIES: &[&str] = &[
    "Browsers",
    "Multimedia and photos",
    "Office, PDF and mail",
    "Tools",
    "Games",
    "Developers",
    "Libraries apps need",
];

/// The most used apps, offered as ticks: (winget id, name, its group in [`CATEGORIES`]). All have an installer winget can
/// run quietly (checked 2026-12-01).
pub const POPULAR: &[(&str, &str, &str)] = &[
    ("Google.Chrome", "Google Chrome", "Browsers"),
    ("Mozilla.Firefox", "Mozilla Firefox", "Browsers"),
    ("Brave.Brave", "Brave", "Browsers"),
    ("LibreWolf.LibreWolf", "LibreWolf", "Browsers"),
    ("VideoLAN.VLC", "VLC media player", "Multimedia and photos"),
    ("clsid2.mpc-hc", "MPC-HC", "Multimedia and photos"),
    ("Audacity.Audacity", "Audacity", "Multimedia and photos"),
    (
        "OBSProject.OBSStudio",
        "OBS Studio",
        "Multimedia and photos",
    ),
    ("HandBrake.HandBrake", "HandBrake", "Multimedia and photos"),
    ("GIMP.GIMP.3", "GIMP", "Multimedia and photos"),
    ("KDE.Krita", "Krita", "Multimedia and photos"),
    (
        "TheDocumentFoundation.LibreOffice",
        "LibreOffice",
        "Office, PDF and mail",
    ),
    (
        "ONLYOFFICE.DesktopEditors",
        "ONLYOFFICE",
        "Office, PDF and mail",
    ),
    (
        "Adobe.Acrobat.Reader.64-bit",
        "Adobe Acrobat Reader",
        "Office, PDF and mail",
    ),
    (
        "Mozilla.Thunderbird",
        "Mozilla Thunderbird",
        "Office, PDF and mail",
    ),
    ("Zoom.Zoom", "Zoom", "Office, PDF and mail"),
    ("7zip.7zip", "7-Zip", "Tools"),
    ("Notepad++.Notepad++", "Notepad++", "Tools"),
    ("Microsoft.PowerToys", "PowerToys", "Tools"),
    ("voidtools.Everything", "Everything", "Tools"),
    ("ShareX.ShareX", "ShareX", "Tools"),
    ("WinDirStat.WinDirStat", "WinDirStat", "Tools"),
    ("KeePassXCTeam.KeePassXC", "KeePassXC", "Tools"),
    ("CPUID.CPU-Z", "CPU-Z", "Tools"),
    ("REALiX.HWiNFO", "HWiNFO", "Tools"),
    (
        "CrystalDewWorld.CrystalDiskInfo",
        "CrystalDiskInfo",
        "Tools",
    ),
    ("qBittorrent.qBittorrent", "qBittorrent", "Tools"),
    ("Valve.Steam", "Steam", "Games"),
    (
        "EpicGames.EpicGamesLauncher",
        "Epic Games Launcher",
        "Games",
    ),
    ("GOG.Galaxy", "GOG GALAXY", "Games"),
    ("ElectronicArts.EADesktop", "EA app", "Games"),
    ("Ubisoft.Connect", "Ubisoft Connect", "Games"),
    (
        "Microsoft.VisualStudioCode",
        "Visual Studio Code",
        "Developers",
    ),
    ("Git.Git", "Git", "Developers"),
    ("Python.Python.3.13", "Python 3.13", "Developers"),
    (
        "Microsoft.VCRedist.2015+.x64",
        "Visual C++ 2015-2022",
        "Libraries apps need",
    ),
    (
        "Microsoft.DotNet.DesktopRuntime.8",
        ".NET Desktop Runtime 8",
        "Libraries apps need",
    ),
    (
        "Microsoft.DotNet.DesktopRuntime.9",
        ".NET Desktop Runtime 9",
        "Libraries apps need",
    ),
];

/// The drivers offered: (id, name, detail).
pub const DRIVERS: &[(&str, &str, &str)] = &[
    (
        "nvidia",
        "NVIDIA GeForce",
        "The newest Game Ready driver for GeForce cards in desktop PCs (about 1 GB)",
    ),
    (
        "amd-gpu",
        "AMD Radeon",
        "The newest AMD Software: Adrenalin Edition for Radeon RX cards (about 900 MB)",
    ),
    ("amd-chipset", "AMD chipset", "For Ryzen PCs (AM4 / AM5)"),
    (
        "intel-gpu",
        "Intel Arc / Iris Xe graphics",
        "The newest Intel graphics driver from Microsoft's Update Catalog (about 750 MB) – Windows takes it by itself on a PC with Intel Arc or Iris Xe graphics (Core 11th gen and newer)",
    ),
    (
        "intel",
        "Intel Driver & Support Assistant",
        "For the other Intel drivers (Wi-Fi, Bluetooth, chipset) – this app of Intel finds them after the first sign-in",
    ),
];

/// The id of the Intel graphics driver in [`DRIVERS`].
pub const INTEL_GPU: &str = "intel-gpu";
/// The search of the Update Catalog that finds the generic Intel graphics driver (Arc, Iris Xe – one package).
const INTEL_GPU_SEARCH: &str =
    "https://www.catalog.update.microsoft.com/Search.aspx?q=Intel%20Arc%20graphics";
const INTEL_GPU_TITLE: &str = "Intel Corporation Display Driver Update";

/// Apps winget has an outdated copy of (its hash does not match the newer file of the maker): (winget id, the address of
/// the newest at the maker, the name its signature must have, switches beside the quiet ones – those of its manifest). Checked 2026-11-28: MSI Center 2.0.76 at MSI, 2.0.72 in
/// winget.
pub const DIRECT: &[(&str, &str, &str, Option<&str>)] = &[(
    "MSI.MSICenter",
    "https://download-2.msi.com/uti_exe/desktop/MSI-Center.zip",
    "MICRO-STAR INTERNATIONAL",
    Some("/MERGETASKS=!runcode"),
)];

/// The apps of the makers of PCs, notebooks and motherboards, and of mice, keyboards and headsets: (winget id, name,
/// detail, the PowerShell condition of the hardware it is for). Each is installed only on a PC with that hardware: the
/// maker of the PC or its board (`$maker`), a device of that maker plugged in (`$usb`: the ids of all devices).
/// Not here: Lenovo Vantage, Dell SupportAssist and MyASUS are only in the Microsoft Store, which gives its packages
/// only to a signed-in device; Razer Synapse has an installer of its own with no quiet switches; GIGABYTE Control Center
/// is not in winget and gigabyte.com refuses programs (checked 2026-11-28). MSI Center comes from MSI ([`DIRECT`]).
pub const VENDOR: &[(&str, &str, &str, &str)] = &[
    (
        "MSI.MSICenter",
        "MSI Center",
        "MSI notebooks and motherboards (straight from MSI – winget's copy is outdated)",
        "$maker -match 'Micro-Star|\\bMSI\\b'",
    ),
    (
        "HP.SupportAssistant",
        "HP Support Assistant",
        "HP notebooks and PCs",
        "$maker -match '\\bHP\\b|Hewlett'",
    ),
    (
        "Lenovo.SystemUpdate",
        "Lenovo System Update",
        "Lenovo notebooks and PCs: drivers and BIOS (Vantage is Store-only)",
        "$maker -match 'Lenovo'",
    ),
    (
        "Dell.CommandUpdate",
        "Dell Command | Update",
        "Dell notebooks and PCs: drivers and BIOS (SupportAssist is Store-only)",
        "$maker -match 'Dell'",
    ),
    (
        "Asus.ArmouryCrate",
        "ASUS Armoury Crate",
        "ASUS notebooks and motherboards – it downloads its parts, so the PC needs the internet (a cable) while Windows sets itself up",
        "$maker -match 'ASUS'",
    ),
    (
        "Logitech.GHUB",
        "Logitech G HUB",
        "Logitech G mice, keyboards and headsets – it downloads its parts, so the PC needs the internet (a cable) while Windows sets itself up",
        "$usb -match 'VID_046D'",
    ),
    (
        "Corsair.iCUE.5",
        "Corsair iCUE 5",
        "Corsair mice, keyboards, headsets and RGB – it downloads its parts, so the PC needs the internet (a cable) while Windows sets itself up",
        "$usb -match 'VID_1B1C'",
    ),
    (
        "SteelSeries.GG",
        "SteelSeries GG",
        "SteelSeries mice, keyboards and headsets",
        "$usb -match 'VID_1038'",
    ),
    (
        "Logitech.OptionsPlus",
        "Logi Options+",
        "Logitech office mice and keyboards (MX, Ergo…)",
        "$usb -match 'VID_046D'",
    ),
    (
        "Microsoft.MouseandKeyboardCenter",
        "Microsoft Mouse and Keyboard Center",
        "Microsoft mice and keyboards",
        "$usb -match 'VID_045E'",
    ),
    (
        "TurtleBeach.ROCCATSwarm",
        "ROCCAT Swarm",
        "ROCCAT mice and keyboards",
        "$usb -match 'VID_1E7D'",
    ),
    (
        "Elgato.StreamDeck",
        "Elgato Stream Deck",
        "Stream Deck panels",
        "$usb -match 'VID_0FD9'",
    ),
    (
        "NZXT.CAM",
        "NZXT CAM",
        "NZXT coolers, fans and RGB",
        "$usb -match 'VID_1E71'",
    ),
];

/// An app of [`VENDOR`] for a plugged-in device (mouse, keyboard, headset…), not for the PC or its board.
pub fn for_device(condition: &str) -> bool {
    condition.starts_with("$usb")
}

/// The hardware condition of an app of [`VENDOR`] (None for the others).
pub fn hardware_check(id: &str) -> Option<&'static str> {
    VENDOR
        .iter()
        .find(|v| v.0.eq_ignore_ascii_case(id))
        .map(|v| v.3)
}

/// The winget package behind the Intel choice.
pub const INTEL_DSA: &str = "Intel.IntelDriverAndSupportAssistant";

/// The folder of the apps in the image and in the work folder (in Windows\Setup\Scripts).
pub const DIR: &str = "HeMiMizer-apps";
/// The script that installs them, next to it.
pub const SCRIPT: &str = "HeMiMizer-apps.ps1";

/// Everything downloaded and ready to go into each edition.
#[derive(Default)]
pub struct Prepared {
    /// the folder with the installers (copied into the image as Windows\Setup\Scripts\HeMiMizer-apps)
    pub dir: PathBuf,
    /// the lines of the script that install them, in order
    lines: Vec<String>,
    /// app packages provisioned into the image: (package, its dependencies)
    pub appx: Vec<(PathBuf, Vec<PathBuf>)>,
    /// folders of drivers (.inf) added to the driver store of the image (Windows takes them on that hardware)
    pub drivers: Vec<PathBuf>,
    /// the names, for the result
    pub names: Vec<String>,
    /// the processor of the image ("x64", "arm64")
    pub arch: String,
}

impl Prepared {
    /// The installing part of the script exists.
    pub fn has_script(&self) -> bool {
        !self.lines.is_empty()
    }
}

/// What a quiet installation needs, by the type of the installer.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Type {
    Msi,
    Inno,
    Nullsoft,
    Burn,
    /// an .exe with its own switches (from the manifest)
    Exe,
    Appx,
}

/// The type of a winget installer ("wix", "inno"…) – None for those that cannot be installed quietly here (zip,
/// portable, a web app…).
fn type_of(name: &str) -> Option<Type> {
    Some(match name.to_lowercase().as_str() {
        "msi" | "wix" => Type::Msi,
        "inno" => Type::Inno,
        "nullsoft" => Type::Nullsoft,
        "burn" => Type::Burn,
        "exe" => Type::Exe,
        "msix" | "appx" => Type::Appx,
        _ => return None,
    })
}

/// The quiet switches when the manifest names none.
fn default_quiet(t: Type) -> Option<&'static str> {
    match t {
        Type::Msi => Some("/qn /norestart"),
        Type::Inno => Some("/VERYSILENT /SUPPRESSMSGBOXES /NORESTART /SP-"),
        Type::Nullsoft => Some("/S"),
        Type::Burn => Some("/quiet /norestart"),
        Type::Exe | Type::Appx => None,
    }
}

/// What a manifest of `winget download` says.
#[derive(Default, Debug, PartialEq)]
struct Manifest {
    kind: Option<String>,
    silent: Option<String>,
    custom: Option<String>,
    /// a zip: the type of the installer in it and its path inside
    nested_kind: Option<String>,
    nested_file: Option<String>,
}

fn read_manifest(yaml: &str) -> Manifest {
    let value = |key: &str| {
        yaml.lines()
            .map(|l| l.trim().trim_start_matches("- "))
            .find_map(|l| l.strip_prefix(key))
            .map(|v| v.trim().trim_matches(['\'', '"']).to_string())
            .filter(|v| !v.is_empty())
    };
    Manifest {
        kind: value("InstallerType:"),
        silent: value("Silent:"),
        custom: value("Custom:"),
        nested_kind: value("NestedInstallerType:"),
        nested_file: value("RelativeFilePath:"),
    }
}

/// The type of an installer from a folder, by its content.
fn type_of_file(file: &Path) -> Option<Type> {
    let ext = file
        .extension()
        .map(|e| e.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    if ext == "msi" {
        return Some(Type::Msi);
    }
    if ext != "exe" {
        return None;
    }
    let bytes = std::fs::read(file).ok()?;
    let has = |s: &[u8]| bytes.windows(s.len()).any(|w| w == s);
    if has(b"Inno Setup") {
        Some(Type::Inno)
    } else if has(b"Nullsoft") {
        Some(Type::Nullsoft)
    } else if has(b".wixburn") {
        Some(Type::Burn)
    } else {
        None
    }
}

/// A PowerShell string in single quotes.
fn q(s: &str) -> String {
    format!("'{}'", s.replace('\'', "''"))
}

/// The line of the script that installs a file of the apps folder (`rel` inside it) quietly.
fn install_line(title: &str, rel: &str, t: Type, quiet: &str, custom: Option<&str>) -> String {
    let args = match custom {
        Some(c) => format!("{quiet} {c}"),
        None => quiet.to_string(),
    };
    format!(
        "Install {} {} {} {}",
        q(title),
        q(rel),
        q(&args),
        q(if t == Type::Msi { "msi" } else { "exe" })
    )
}

/// The processors tried for an image, best first: Windows on Arm runs x64 and x86 apps too, x64 Windows x86 ones;
/// then "neutral" (a zip of ASUS…) and, last, none named (some manifests are found only so – HP Support Assistant).
fn archs(arch: &str) -> &'static [&'static str] {
    if arch == "arm64" {
        &["arm64", "x64", "x86", "neutral", ""]
    } else {
        &["x64", "x86", "neutral", ""]
    }
}

/// winget download into an empty `dir` for that processor (for all users, or any scope).
fn winget_download(id: &str, arch: &str, machine: bool, dir: &Path) -> Result<(), String> {
    let d = dir.display().to_string();
    let _ = std::fs::remove_dir_all(dir);
    std::fs::create_dir_all(dir).map_err(|e| format!("{d}: {e}"))?;
    let mut args = vec![
        "download",
        "--id",
        id,
        "--exact",
        "--source",
        "winget",
        "--download-directory",
        &d,
        "--accept-source-agreements",
        "--accept-package-agreements",
        "--disable-interactivity",
    ];
    if !arch.is_empty() {
        args.extend(["--architecture", arch]);
    }
    if machine {
        args.extend(["--scope", "machine"]);
    }
    let o = sys::exec("winget.exe", &args)?;
    if o.code == 0 {
        return Ok(());
    }
    let last = o
        .text
        .lines()
        .map(str::trim)
        .rfind(|l| !l.is_empty() && !l.chars().all(|c| "-\\|/█▒ ".contains(c)))
        .unwrap_or("")
        .to_string();
    Err(format!("{id}: winget download – {last}"))
}

/// The files of a folder (and its subfolders) whose extension is one of `exts`.
fn files_in(dir: &Path, exts: &[&str]) -> Vec<PathBuf> {
    let mut out = Vec::new();
    for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let p = e.path();
        if p.is_dir() {
            out.extend(files_in(&p, exts));
        } else if p
            .extension()
            .is_some_and(|x| exts.iter().any(|e| x.eq_ignore_ascii_case(e)))
        {
            out.push(p);
        }
    }
    out.sort();
    out
}

/// One winget package downloaded into `dir` (`rel` = its name inside the apps folder) and turned into a line of the
/// script or an app package.
/// Tries the processors and scopes in turn and takes the first installer that can be installed quietly.
fn winget_app(id: &str, arch: &str, dir: &Path, rel: &str, p: &mut Prepared) -> Result<(), String> {
    let mut last = String::new();
    for a in archs(arch) {
        for machine in [true, false] {
            match winget_download(id, a, machine, dir).and_then(|()| winget_take(id, dir, rel, p)) {
                Ok(()) => return Ok(()),
                Err(e) => last = e,
            }
        }
    }
    let _ = std::fs::remove_dir_all(dir);
    Err(last)
}

/// The package downloaded into `dir`: a line of the script, or an app package to provision.
fn winget_take(id: &str, dir: &Path, rel: &str, p: &mut Prepared) -> Result<(), String> {
    // its own manifest (next to it, not one of its Dependencies)
    let yaml = files_in(dir, &["yaml"])
        .into_iter()
        .find(|y| y.parent() == Some(dir))
        .ok_or_else(|| format!("{id}: winget gave no manifest"))?;
    let m = read_manifest(&std::fs::read_to_string(&yaml).unwrap_or_default());
    let (silent, custom) = (m.silent.clone(), m.custom.clone());
    let mut kind_name = m.kind.clone().unwrap_or_default();
    // a zip: unpacked now (tar.exe of Windows), the installer in it is what runs
    let mut nested: Option<String> = None;
    if kind_name.eq_ignore_ascii_case("zip") {
        let (Some(nk), Some(nf)) = (m.nested_kind.clone(), m.nested_file.clone()) else {
            return Err(format!("{id}: its zip names no installer inside"));
        };
        let zip = std::fs::read_dir(dir)
            .into_iter()
            .flatten()
            .flatten()
            .map(|e| e.path())
            .find(|f| f.extension().is_some_and(|x| x.eq_ignore_ascii_case("zip")))
            .ok_or_else(|| format!("{id}: winget gave no zip"))?;
        let into = dir.join("x");
        std::fs::create_dir_all(&into).map_err(|e| e.to_string())?;
        let o = sys::exec(
            "tar.exe",
            &[
                "-xf",
                &zip.display().to_string(),
                "-C",
                &into.display().to_string(),
            ],
        )?;
        let _ = std::fs::remove_file(&zip);
        if o.code != 0 || !into.join(&nf).is_file() {
            return Err(format!("{id}: its zip could not be unpacked"));
        }
        kind_name = nk;
        nested = Some(format!(r"x\{}", nf.replace('/', "\\")));
    }
    let t = type_of(&kind_name).ok_or_else(|| {
        format!(
            "{id}: its installer ({kind_name}) cannot be installed from the image – leave it out"
        )
    })?;
    let name = if id.eq_ignore_ascii_case(INTEL_DSA) {
        "Intel Driver & Support Assistant"
    } else if let Some(v) = VENDOR.iter().find(|v| v.0.eq_ignore_ascii_case(id)) {
        v.1
    } else {
        POPULAR
            .iter()
            .find(|(i, _, _)| i.eq_ignore_ascii_case(id))
            .map_or(id, |(_, n, _)| n)
    };
    if t == Type::Appx {
        let mut pkgs = files_in(dir, &["msix", "msixbundle", "appx", "appxbundle"]);
        let main = pkgs
            .iter()
            .position(|f| f.parent() == Some(dir))
            .ok_or_else(|| format!("{id}: winget gave no app package"))?;
        let main = pkgs.remove(main);
        p.appx.push((main, pkgs));
        p.names.push(name.to_string());
        return Ok(());
    }
    let fname = match nested {
        Some(n) => n,
        None => std::fs::read_dir(dir)
            .into_iter()
            .flatten()
            .flatten()
            .map(|e| e.path())
            .find(|f| {
                f.is_file()
                    && f.extension().is_some_and(|x| {
                        x.eq_ignore_ascii_case("exe") || x.eq_ignore_ascii_case("msi")
                    })
            })
            .and_then(|f| f.file_name().map(|n| n.to_string_lossy().into_owned()))
            .ok_or_else(|| format!("{id}: winget gave no installer"))?,
    };
    let quiet = silent
        .or_else(|| default_quiet(t).map(str::to_string))
        .ok_or_else(|| format!("{id}: its installer has no quiet switches – leave it out"))?;
    let _ = std::fs::remove_file(&yaml);
    let line = install_line(
        name,
        &format!(r"{rel}\{fname}"),
        t,
        &quiet,
        custom.as_deref(),
    );
    // made for some hardware only (a maker, a board, a mouse…): installed only on a PC that has it
    p.lines.push(match hardware_check(id) {
        Some(check) => format!("if ({check}) {{ {line} }}"),
        None => line,
    });
    p.names.push(name.to_string());
    Ok(())
}

/// The newest GeForce Game Ready driver for desktop PCs (DCH, WHQL, Windows 10/11 64-bit), from NVIDIA's lookup.
fn nvidia_url() -> Result<String, String> {
    // psid/pfid of a GeForce RTX 40 card: the Game Ready driver is one package for all GeForce desktop cards
    let t = sys::fetch(
        "https://gfwsl.geforce.com/services_toolkit/services/com/nvidia/services/AjaxDriverService.php?func=DriverManualLookup&psid=127&pfid=1022&osID=57&languageCode=1033&beta=0&isWHQL=1&dltype=-1&dch=1&upCRD=0&qnf=0&sort1=0&numberOfResults=1",
        None,
    )?;
    let v: serde_json::Value = serde_json::from_str(&t).map_err(|e| format!("NVIDIA: {e}"))?;
    let url = v["IDS"][0]["downloadInfo"]["DownloadURL"]
        .as_str()
        .unwrap_or("");
    if url.starts_with("https://") && url.to_lowercase().ends_with(".exe") {
        Ok(url.to_string())
    } else {
        Err("NVIDIA: the download link was not found".into())
    }
}

/// The text of a cell of a table (after "<td"): without its tags, the spaces joined.
fn cell_text(cell: &str) -> String {
    let inner = cell.split_once('>').map_or("", |(_, r)| r);
    let inner = inner.split("</td>").next().unwrap_or("");
    let mut out = String::new();
    let mut tag = false;
    for c in inner.chars() {
        match c {
            '<' => tag = true,
            '>' => {
                tag = false;
                out.push(' ');
            }
            _ if !tag => out.push(c),
            _ => {}
        }
    }
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// From a search page of the Update Catalog: the update id and version of the newest driver whose title starts with
/// `title`. A version is there once for each version of Windows, and a few times changed for a PC maker (a little other
/// size): the most common size is the generic package.
fn newest_driver(page: &str, title: &str) -> Option<(String, String)> {
    let mut rows: Vec<(String, String, String)> = Vec::new();
    for part in page.split("<tr id=\"").skip(1) {
        let (Some(id), Some(rest)) = (part.get(..36), part.get(36..)) else {
            continue;
        };
        if !rest.starts_with("_R") || !id.chars().all(|c| c.is_ascii_hexdigit() || c == '-') {
            continue;
        }
        let row = &part[..part.find("</tr>").unwrap_or(part.len())];
        // the cells: 1 the title, 5 the version, 6 the size ("756.5 MB 793216802")
        let cells: Vec<String> = row.split("<td").skip(1).map(cell_text).collect();
        if cells.len() < 7 || !cells[1].starts_with(title) {
            continue;
        }
        let bytes = cells[6].rsplit(' ').next().unwrap_or("").to_string();
        rows.push((id.to_string(), cells[5].clone(), bytes));
    }
    let key = |v: &str| {
        v.split('.')
            .map(|n| n.parse::<u32>().unwrap_or(0))
            .collect::<Vec<_>>()
    };
    let newest = rows.iter().map(|r| key(&r.1)).max()?;
    let of_it: Vec<&(String, String, String)> =
        rows.iter().filter(|r| key(&r.1) == newest).collect();
    let copies = |r: &&(String, String, String)| of_it.iter().filter(|o| o.2 == r.2).count();
    let most = of_it.iter().map(copies).max()?;
    let common = of_it.iter().find(|r| copies(r) == most)?;
    Some((common.0.clone(), common.1.clone()))
}

/// The address of the file of an update of the Update Catalog (its download dialog).
fn catalog_file(update: &str) -> Result<String, String> {
    let body = format!(
        "updateIDs=[{{\"size\":0,\"languages\":\"\",\"uidInfo\":\"{update}\",\"updateID\":\"{update}\"}}]"
    );
    let o = sys::exec(
        "curl.exe",
        &[
            "-sSL",
            "--fail",
            "--retry",
            "2",
            "-A",
            sys::USER_AGENT,
            "--data-urlencode",
            &body,
            "https://www.catalog.update.microsoft.com/DownloadDialog.aspx",
        ],
    )?;
    o.text
        .split(".url = '")
        .skip(1)
        .filter_map(|s| s.split('\'').next())
        .find(|u| {
            u.starts_with("https://catalog.s.download.windowsupdate.com/")
                && u.to_lowercase().ends_with(".cab")
        })
        .map(str::to_string)
        .ok_or_else(|| "Update Catalog: the download link was not found".into())
}

/// The newest Intel graphics driver (Arc, Iris Xe) from Microsoft's Update Catalog, unpacked into `dir`: checked by the
/// SHA-1 in the name of its file and by Microsoft's signature. Returns its version.
fn intel_gpu(dir: &Path) -> Result<String, String> {
    let page = sys::fetch(INTEL_GPU_SEARCH, None)?;
    let (update, version) = newest_driver(&page, INTEL_GPU_TITLE)
        .ok_or("Intel: no graphics driver found in Microsoft's Update Catalog")?;
    let url = catalog_file(&update)?;
    let name = url.rsplit('/').next().unwrap_or("intel.cab").to_string();
    // the names of the catalog: <guid>_<SHA-1 of the file>.cab
    let want = name
        .trim_end_matches(".cab")
        .rsplit('_')
        .next()
        .unwrap_or("")
        .to_lowercase();
    let _ = std::fs::remove_dir_all(dir);
    std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    let cab = dir.join(&name);
    sys::download_raw(&url, &cab, None)?;
    let checked = (|| {
        if want.len() == 40 && sys::sha1_of(&cab)? != want {
            return Err(
                "Intel: the driver from the Update Catalog is damaged (its SHA-1 does not match)"
                    .to_string(),
            );
        }
        let (status, signer) = sys::signature(&cab)?;
        if status != "Valid" || !signer.contains("Microsoft") {
            return Err(format!(
                "Intel: the driver has no valid signature of Microsoft ({status})"
            ));
        }
        let o = sys::exec(
            "expand.exe",
            &[
                &cab.display().to_string(),
                "-F:*",
                &dir.display().to_string(),
            ],
        )?;
        if o.code != 0 || files_in(dir, &["inf"]).is_empty() {
            return Err(format!(
                "Intel: the driver could not be unpacked ({})",
                o.text.trim()
            ));
        }
        Ok(())
    })();
    let _ = std::fs::remove_file(&cab);
    if let Err(e) = checked {
        let _ = std::fs::remove_dir_all(dir);
        return Err(e);
    }
    Ok(version)
}

/// An app of [`DIRECT`] downloaded from its maker into `dir` and turned into a line of the script: the installer (in a
/// zip or not) must be Inno Setup / NSIS / WiX / MSI and signed by its maker.
fn direct_app(
    id: &str,
    (url, signer, custom): (&str, &str, Option<&str>),
    dir: &Path,
    rel: &str,
    p: &mut Prepared,
) -> Result<(), String> {
    let _ = std::fs::remove_dir_all(dir);
    std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    let name = url.rsplit('/').next().unwrap_or("download").to_string();
    let file = dir.join(&name);
    sys::download_raw(url, &file, None)?;
    if name.to_lowercase().ends_with(".zip") {
        let o = sys::exec(
            "tar.exe",
            &[
                "-xf",
                &file.display().to_string(),
                "-C",
                &dir.display().to_string(),
            ],
        )?;
        let _ = std::fs::remove_file(&file);
        if o.code != 0 {
            return Err(format!("{id}: its zip could not be unpacked"));
        }
    }
    let installer = files_in(dir, &["exe", "msi"])
        .into_iter()
        .next()
        .ok_or_else(|| format!("{id}: the download has no installer"))?;
    let t = type_of_file(&installer)
        .ok_or_else(|| format!("{id}: its installer has no known quiet switches"))?;
    let (status, by) = sys::signature(&installer)?;
    if status != "Valid" || !by.to_uppercase().contains(signer) {
        return Err(format!(
            "{id}: the installer is not signed by {signer} ({status})"
        ));
    }
    let inside = installer
        .strip_prefix(dir)
        .map_err(|e| e.to_string())?
        .display()
        .to_string();
    let title = VENDOR
        .iter()
        .find(|v| v.0.eq_ignore_ascii_case(id))
        .map_or(id, |v| v.1);
    let line = install_line(
        title,
        &format!(r"{rel}\{inside}"),
        t,
        default_quiet(t).unwrap_or(""),
        custom,
    );
    p.lines.push(match hardware_check(id) {
        Some(check) => format!("if ({check}) {{ {line} }}"),
        None => line,
    });
    p.names.push(title.to_string());
    Ok(())
}

/// Downloads a driver into `dir` (signature checked by `sys::download`); returns its file name.
fn driver_file(url: &str, dir: &Path, referer: Option<&str>) -> Result<String, String> {
    let name = url
        .rsplit('/')
        .next()
        .unwrap_or("driver.exe")
        .split('?')
        .next()
        .unwrap_or("driver.exe")
        .to_string();
    sys::download(url, &dir.join(&name), referer)?;
    Ok(name)
}

/// Downloads everything chosen into `w\HeMiMizer-apps` for an image of `arch` ("x64" / "arm64"): the drivers first
/// (they go first in the script too), then the apps of winget, then the installers of the folder.
pub fn prepare(
    winget: &[String],
    drivers: &[String],
    installers: &[PathBuf],
    arch: &str,
    w: &Path,
    log: &dyn Fn(String),
) -> Result<Prepared, String> {
    let dir = w.join(DIR);
    let _ = std::fs::remove_dir_all(&dir);
    let mut p = Prepared {
        dir: dir.clone(),
        arch: arch.to_string(),
        ..Default::default()
    };
    let on = |id: &str| drivers.iter().any(|d| d == id);
    // the drivers of NVIDIA and AMD are for x64 PCs only
    if arch == "x64" {
        if on("amd-chipset") {
            log("Downloading the AMD chipset driver".into());
            let d = dir.join("amd-chipset");
            let f = driver_file(
                &crate::drivers::url_chipset()?,
                &d,
                Some("https://www.amd.com/"),
            )?;
            p.lines.push(format!(
                "if ((Get-CimInstance Win32_Processor).Name -match 'AMD') {{ {} }}",
                install_line(
                    "AMD chipset driver",
                    &format!(r"amd-chipset\{f}"),
                    Type::Nullsoft,
                    "/S",
                    None
                )
            ));
            p.names.push("AMD chipset driver".into());
        }
        if on("nvidia") {
            log("Downloading the NVIDIA driver (about 1 GB)".into());
            let d = dir.join("nvidia");
            let f = driver_file(&nvidia_url()?, &d, None)?;
            p.lines.push(format!("if ($gpu -match 'VEN_10DE|NVIDIA') {{ Unpacked 'NVIDIA driver' {} 'setup.exe' '-s -noreboot -noeula' }}", q(&format!(r"nvidia\{f}"))));
            p.names.push("NVIDIA driver".into());
        }
        if on("amd-gpu") {
            log("Downloading the AMD Radeon driver (about 900 MB)".into());
            let d = dir.join("amd-gpu");
            let f = driver_file(
                &crate::drivers::url_gpu()?,
                &d,
                Some("https://www.amd.com/"),
            )?;
            p.lines.push(format!("if ($gpu -match 'VEN_1002|Radeon') {{ Unpacked 'AMD Radeon driver' {} 'Setup.exe' '-INSTALL' }}", q(&format!(r"amd-gpu\{f}"))));
            p.names.push("AMD Radeon driver".into());
        }
        if on(INTEL_GPU) {
            log("Downloading the Intel graphics driver from Microsoft's Update Catalog (about 750 MB)".into());
            // outside the apps folder: it goes into the driver store, not to Windows\Setup\Scripts
            let d = w.join("HeMiMizer-drivers").join(INTEL_GPU);
            let version = intel_gpu(&d)?;
            p.drivers.push(d);
            p.names.push(format!("Intel graphics driver {version}"));
        }
    }
    let mut ids: Vec<String> = winget.to_vec();
    if on("intel") && !ids.iter().any(|i| i.eq_ignore_ascii_case(INTEL_DSA)) {
        ids.insert(0, INTEL_DSA.to_string());
    }
    for (k, id) in ids.iter().enumerate() {
        crate::iso::go_on()?;
        log(format!(
            "Downloading the apps – {id} ({} of {})",
            k + 1,
            ids.len()
        ));
        let rel = format!("w{}", k + 1);
        match DIRECT.iter().find(|d| d.0.eq_ignore_ascii_case(id)) {
            Some((_, url, signer, custom)) => {
                direct_app(id, (url, signer, *custom), &dir.join(&rel), &rel, &mut p)?
            }
            None => winget_app(id, arch, &dir.join(&rel), &rel, &mut p)?,
        }
    }
    // the installers of the folder: all checked before anything is copied
    let mut bad = Vec::new();
    let typed: Vec<(PathBuf, Option<Type>)> = installers
        .iter()
        .map(|f| (f.clone(), type_of_file(f)))
        .collect();
    for (f, t) in &typed {
        if t.is_none() {
            bad.push(
                f.file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default(),
            );
        }
    }
    if !bad.is_empty() {
        return Err(format!(
            "These installers have no known quiet switches, so they cannot be installed from the image: {} (use an .msi or their winget id instead)",
            bad.join(", ")
        ));
    }
    for (k, (f, t)) in typed.iter().enumerate() {
        let t = t.unwrap_or(Type::Msi);
        let rel = format!("u{}", k + 1);
        let fname = f
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        log(format!("Adding {fname}"));
        let d = dir.join(&rel);
        std::fs::create_dir_all(&d).map_err(|e| format!("{}: {e}", d.display()))?;
        std::fs::copy(f, d.join(&fname)).map_err(|e| format!("{}: {e}", f.display()))?;
        let title = f
            .file_stem()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        p.lines.push(install_line(
            &title,
            &format!(r"{rel}\{fname}"),
            t,
            default_quiet(t).unwrap_or(""),
            None,
        ));
        p.names.push(title);
    }
    Ok(p)
}

/// The script run by unattend.xml in the specialize pass (Windows PowerShell 5.1, as SYSTEM; saved as UTF-8 with its mark): installs everything quietly, one
/// after another (at most 45 minutes each), writes what it did to Windows\Logs\HeMiMizer-apps.log and removes itself
/// and the installers.
pub fn script(p: &Prepared) -> String {
    let head = r#"# HeMiMizer: installs the apps and drivers built into this Windows ISO, quietly, while Windows sets itself up.
param([string]$From = '?')
$ErrorActionPreference = 'Continue'
$root = Join-Path $PSScriptRoot '@@DIR@@'
Start-Transcript -Path (Join-Path $env:SystemRoot 'Logs\HeMiMizer-apps.log') -Append | Out-Null
# before its driver a card is "Microsoft Basic Display Adapter": told apart by the vendor in its id too (PCI\VEN_10DE NVIDIA, VEN_1002 AMD)
$gpu = (Get-CimInstance Win32_VideoController | ForEach-Object { "$($_.Name) $($_.PNPDeviceID)" }) -join ', '
# the maker of the PC and of its board, and every device (USB ids of mice, keyboards...), for the apps made for them
$maker = "$((Get-CimInstance Win32_ComputerSystem).Manufacturer) $((Get-CimInstance Win32_BaseBoard).Manufacturer)"
$usb = (Get-CimInstance Win32_PnPEntity | ForEach-Object DeviceID) -join ' '
Write-Host "Started by: $From"
Write-Host "Maker: $maker"
Write-Host "Graphics: $gpu"
function Wait-Ended($p, $what) {
    if (-not $p.WaitForExit(45 * 60 * 1000)) { try { $p.Kill() } catch { }; Write-Host "   $what took too long - stopped"; return }
    Write-Host "   $what ended with code $($p.ExitCode)"
}
function Install($title, $rel, $quiet, $kind) {
    $file = Join-Path $root $rel
    Write-Host "== $title"
    if ($kind -eq 'msi') { $p = Start-Process -FilePath "$env:SystemRoot\System32\msiexec.exe" -ArgumentList "/i `"$file`" $quiet" -PassThru }
    else { $p = Start-Process -FilePath $file -ArgumentList $quiet -PassThru }
    Wait-Ended $p $title
}
function Unpacked($title, $rel, $setup, $quiet) {
    $file = Join-Path $root $rel
    $to = Join-Path $env:SystemRoot "Temp\HeMiMizer-$([IO.Path]::GetFileNameWithoutExtension($file))"
    Write-Host "== $title"
    New-Item -ItemType Directory -Force -Path $to | Out-Null
    & "$env:SystemRoot\System32\tar.exe" -xf $file -C $to 2>$null
    $exe = Join-Path $to $setup
    if (Test-Path -LiteralPath $exe) { $p = Start-Process -FilePath $exe -ArgumentList $quiet -WorkingDirectory $to -PassThru }
    else { $p = Start-Process -FilePath $file -ArgumentList $quiet -PassThru }
    Wait-Ended $p $title
    Remove-Item -LiteralPath $to -Recurse -Force -ErrorAction SilentlyContinue
}
"#;
    let tail = r#"Remove-Item -LiteralPath $root -Recurse -Force -ErrorAction SilentlyContinue
Stop-Transcript | Out-Null
Remove-Item -LiteralPath $PSCommandPath -Force -ErrorAction SilentlyContinue
"#;
    let body: String = p.lines.iter().map(|l| format!("{l}\n")).collect();
    format!("{}{body}{tail}", head.replace("@@DIR@@", DIR)).replace('\n', "\r\n")
}

/// The command that runs the script when it is there (`from` goes to its log: which way started it).
pub fn command(from: &str) -> String {
    format!(
        r"cmd.exe /c if exist %SystemRoot%\Setup\Scripts\{SCRIPT} %SystemRoot%\System32\WindowsPowerShell\v1.0\powershell.exe -NoProfile -ExecutionPolicy Bypass -File %SystemRoot%\Setup\Scripts\{SCRIPT} -From {from}"
    )
}

/// The line of SetupComplete.cmd (added to one the image may already have).
pub fn setup_complete_line() -> String {
    format!(
        "{}\r\n",
        command("SetupComplete").trim_start_matches("cmd.exe /c ")
    )
}

/// Windows\Panther\unattend.xml of the image: the script in the specialize pass (RunSynchronous, as SYSTEM, before the
/// first sign-in). The processor in it must be the one of the image.
pub fn unattend(arch: &str) -> String {
    let arch = if arch == "arm64" { "arm64" } else { "amd64" };
    let cmd = command("unattend");
    format!(
        r#"<?xml version="1.0" encoding="utf-8"?>
<unattend xmlns="urn:schemas-microsoft-com:unattend">
  <settings pass="specialize">
    <component name="Microsoft-Windows-Deployment" processorArchitecture="{arch}" publicKeyToken="31bf3856ad364e35" language="neutral" versionScope="nonSxS" xmlns:wcm="http://schemas.microsoft.com/WMIConfig/2002/State">
      <RunSynchronous>
        <RunSynchronousCommand wcm:action="add">
          <Order>1</Order>
          <Description>HeMiMizer apps and drivers</Description>
          <Path>{cmd}</Path>
        </RunSynchronousCommand>
      </RunSynchronous>
    </component>
  </settings>
</unattend>
"#
    )
    .replace('\n', "\r\n")
}

/// Copies a folder into another (both made as needed).
pub fn copy_dir(from: &Path, to: &Path) -> Result<(), String> {
    std::fs::create_dir_all(to).map_err(|e| format!("{}: {e}", to.display()))?;
    for e in std::fs::read_dir(from)
        .map_err(|e| format!("{}: {e}", from.display()))?
        .flatten()
    {
        let (src, dst) = (e.path(), to.join(e.file_name()));
        if src.is_dir() {
            copy_dir(&src, &dst)?;
        } else {
            std::fs::copy(&src, &dst).map_err(|e| format!("{}: {e}", src.display()))?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_a_manifest() {
        let y = "PackageIdentifier: 7zip.7zip\nInstallers:\n- Architecture: x64\n  InstallerType: wix\n  InstallerSwitches:\n    Silent: /quiet /norestart\n    SilentWithProgress: /passive /norestart\n";
        let m = read_manifest(y);
        assert_eq!(m.kind.as_deref(), Some("wix"));
        assert_eq!(m.silent.as_deref(), Some("/quiet /norestart"));
        assert_eq!(m.custom, None);
        let y = "  NestedInstallerType: inno\n  NestedInstallerFiles:\n  - RelativeFilePath: MSI Center Installer.exe\n  InstallerType: zip\n    Custom: '/MERGETASKS=!runcode'\n";
        let m = read_manifest(y);
        assert_eq!(
            (m.kind.as_deref(), m.silent, m.custom.as_deref()),
            (Some("zip"), None, Some("/MERGETASKS=!runcode"))
        );
        assert_eq!(
            (m.nested_kind.as_deref(), m.nested_file.as_deref()),
            (Some("inno"), Some("MSI Center Installer.exe"))
        );
    }

    #[test]
    fn makes_the_script() {
        let mut p = Prepared::default();
        p.lines.push(install_line(
            "7-Zip",
            r"w1\7z.msi",
            Type::Msi,
            "/quiet /norestart",
            None,
        ));
        assert_eq!(
            hardware_check("logitech.ghub"),
            Some("$usb -match 'VID_046D'")
        );
        p.lines.push(install_line(
            "Bob's app",
            r"u1\a.exe",
            Type::Inno,
            "/VERYSILENT",
            Some("/X"),
        ));
        let s = script(&p);
        assert!(s.contains("Install '7-Zip' 'w1\\7z.msi' '/quiet /norestart' 'msi'"));
        assert!(s.contains("Install 'Bob''s app' 'u1\\a.exe' '/VERYSILENT /X' 'exe'"));
        assert!(s.contains("Join-Path $PSScriptRoot 'HeMiMizer-apps'") && s.is_ascii());
        assert_eq!(type_of("WIX"), Some(Type::Msi));
        assert_eq!(type_of("zip"), None);
    }

    #[test]
    fn finds_the_newest_generic_driver() {
        let row = |id: &str, v: &str, bytes: &str| {
            format!(
                "<tr id=\"{id}_R1\"><td class=\"a\"></td><td><a href=\"#\">\n  Intel Corporation Display Driver Update ({v})\n</a></td><td>Windows 11</td><td>Drivers (Video)</td><td>9/23/2026</td><td>{v}</td><td><span>756.5 MB</span><span>{bytes}</span></td></tr>"
            )
        };
        let page = [
            row(
                "11111111-1111-1111-1111-111111111111",
                "32.0.101.8991",
                "780822766",
            ),
            row(
                "22222222-2222-2222-2222-222222222222",
                "32.0.101.9033",
                "793216900",
            ),
            row(
                "33333333-3333-3333-3333-333333333333",
                "32.0.101.9033",
                "793216802",
            ),
            row(
                "44444444-4444-4444-4444-444444444444",
                "32.0.101.9033",
                "793216802",
            ),
            row(
                "55555555-5555-5555-5555-555555555555",
                "32.0.101.10000",
                "1",
            )
            .replace("Intel Corporation", "Other"),
        ]
        .concat();
        assert_eq!(
            newest_driver(&page, INTEL_GPU_TITLE),
            Some((
                "33333333-3333-3333-3333-333333333333".into(),
                "32.0.101.9033".into()
            ))
        );
        assert_eq!(newest_driver("<html></html>", INTEL_GPU_TITLE), None);
        assert_eq!(
            hardware_check("MSI.MSICenter"),
            Some("$maker -match 'Micro-Star|\\bMSI\\b'")
        );
    }
}

#[cfg(test)]
mod live {
    /// By hand only (downloads ~300 MB): `cargo test winget_live -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn winget_live() {
        let w = std::env::temp_dir().join("hemimizer-apps-test");
        for (id, arch) in [
            ("7zip.7zip", "x64"),
            ("7zip.7zip", "arm64"),
            ("Notepad++.Notepad++", "x64"),
            ("Mozilla.Firefox", "x64"),
            ("Brave.Brave", "x64"),
            ("voidtools.Everything", "arm64"),
            ("Valve.Steam", "x64"),
            ("Intel.IntelDriverAndSupportAssistant", "x64"),
            ("Microsoft.PowerToys", "x64"),
        ]
        .into_iter()
        .filter(|_| std::env::var("VENDOR_ONLY").is_err())
        .chain(
            super::VENDOR
                .iter()
                .map(|v| (v.0, "x64"))
                .filter(|_| std::env::var("VENDOR_ONLY").is_ok()),
        ) {
            let mut p = super::Prepared::default();
            let r = super::winget_app(id, arch, &w.join("x"), "x", &mut p);
            println!("{id} {arch}: {:?} {:?} appx {}", r, p.lines, p.appx.len());
        }
        let _ = std::fs::remove_dir_all(&w);
    }

    /// By hand only (downloads ~1.4 GB): the Intel graphics driver of the Update Catalog and MSI Center of MSI –
    /// `cargo test outside_winget_live -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn outside_winget_live() {
        let w = std::env::temp_dir().join("hemimizer-direct-test");
        let r = super::intel_gpu(&w.join("intel"));
        println!(
            "Intel graphics: {r:?}, {} .inf files",
            super::files_in(&w.join("intel"), &["inf"]).len()
        );
        assert!(r.is_ok());
        for (id, url, signer, custom) in super::DIRECT {
            let mut p = super::Prepared::default();
            let r = super::direct_app(id, (url, signer, *custom), &w.join("d"), "w1", &mut p);
            println!("{id}: {r:?} {:?}", p.lines);
            assert!(r.is_ok());
        }
        let _ = std::fs::remove_dir_all(&w);
    }

    /// By hand only: writes a sample script to %TEMP%\hemimizer-sample.ps1 (to be parsed by PowerShell).
    #[test]
    #[ignore]
    fn sample_script() {
        let mut p = super::Prepared::default();
        p.lines.push(super::install_line(
            "Intel Driver & Support Assistant",
            r"w1\Intel® DSA.exe",
            super::Type::Burn,
            "/quiet /norestart",
            None,
        ));
        p.lines.push(format!("if ($gpu -match 'VEN_10DE|NVIDIA') {{ Unpacked 'NVIDIA driver' {} 'setup.exe' '-s -noreboot -noeula' }}", super::q(r"nvidia\621.40.exe")));
        p.lines.push(format!(
            "if ((Get-CimInstance Win32_Processor).Name -match 'AMD') {{ {} }}",
            super::install_line(
                "AMD chipset driver",
                r"amd-chipset\a.exe",
                super::Type::Nullsoft,
                "/S",
                None
            )
        ));
        std::fs::write(
            std::env::temp_dir().join("hemimizer-sample.ps1"),
            format!("\u{feff}{}", super::script(&p)),
        )
        .unwrap();
        std::fs::write(
            std::env::temp_dir().join("hemimizer-unattend.xml"),
            super::unattend("arm64"),
        )
        .unwrap();
    }
}
