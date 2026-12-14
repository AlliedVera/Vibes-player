//! Puts the icon and version details into Vibes.exe.

fn main() {
    println!("cargo:rerun-if-changed=assets/vibes.ico");
    if std::env::var("CARGO_CFG_WINDOWS").is_ok() {
        let mut res = winresource::WindowsResource::new();
        res.set_icon("assets/vibes.ico").set("ProductName", "Vibes").set("FileDescription", "Vibes music player");
        res.compile().expect("could not embed the icon");
    }
}