#[path = "build_sigs.rs"]
mod sigs;

fn main() {
    println!("cargo:rerun-if-changed=build_sigs.rs");
    let out = std::path::PathBuf::from(std::env::var("OUT_DIR").expect("OUT_DIR")).join("sigtab.rs");
    sigs::generate(std::path::Path::new("src/macrt"), &out);
    println!("cargo:rerun-if-changed=assets/icon.ico");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let mut res = winresource::WindowsResource::new();
        res.set_icon("assets/icon.ico");
        res.set("FileDescription", "Machdock – Mac-Apps unter Windows");
        res.set("ProductName", "Machdock");
        if let Err(e) = res.compile() {
            println!("cargo:warning=Icon-Ressource konnte nicht eingebettet werden: {e}");
        }
    }
}
