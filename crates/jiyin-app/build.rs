//! The app's icon, in the executable: the taskbar, the window and the tray
//! all take it from there.

fn main() {
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let icon = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../ico/icon.ico");
    // Re-run the resource step whenever the user replaces the logo, otherwise
    // Cargo keeps the old icon.res cached and the exe silently reverts to the
    // previous logo after icon.ico is swapped.
    println!("cargo:rerun-if-changed={}", icon.display());
    // `windres` rejects the verbatim `\\?\` prefix `canonicalize` adds, and
    // reads paths in the system code page; keep the copy it opens in OUT_DIR.
    let staged = std::path::PathBuf::from(std::env::var("OUT_DIR").expect("OUT_DIR"))
        .join("icon.ico");
    std::fs::copy(&icon, &staged).expect("the app's icon");
    let mut resource = winresource::WindowsResource::new();
    resource.set_icon(staged.to_str().expect("the icon's path"));
    resource
        .compile()
        .expect("the icon could not be put in the executable");
}
