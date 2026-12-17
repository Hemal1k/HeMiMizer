// Embeds the icon and the version info into HeMiMizer.exe.
fn main() {
    println!("cargo:rerun-if-changed=assets");
    println!("cargo:rerun-if-changed=src");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let mut res = winresource::WindowsResource::new();
    res.set_icon("assets/HeMiMizer.ico")
        .set("FileDescription", "HeMiMizer")
        .set("ProductName", "HeMiMizer")
        .set("CompanyName", "HeMi")
        .set("LegalCopyright", "© Richard Hemala");
    // the manifest (PerMonitorV2, Common Controls 6, asInvoker) comes from gpui (a second one would be a duplicate
    // resource): the release asks for administrator rights itself when it starts (main.rs, elevate)
    res.compile().expect("resources");
}
