//! On Windows, puts the icon and version details into the `.exe`, so
//! Explorer, the taskbar and the installer show them.

fn main() {
    println!("cargo:rerun-if-changed=packaging/windows/artmapper.ico");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let mut res = winresource::WindowsResource::new();
        res.set_icon("packaging/windows/artmapper.ico");
        res.set("ProductName", "ArtMapper");
        res.set("FileDescription", "ArtMapper");
        res.compile().expect("Windows resources");
    }
}
