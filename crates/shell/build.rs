//! Gives the program its icon, its manifest and what Explorer says about it.
fn main() {
    println!("cargo:rerun-if-changed=res");
    if std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc") {
        println!("cargo:rustc-link-arg-bin=goat=/DEPENDENTLOADFLAG:0x800");
    }
    let mut r = winresource::WindowsResource::new();
    r.set_icon("res/goat.ico")
        .set_manifest_file("res/goat.manifest")
        .set("ProductName", "goat")
        .set("FileDescription", "goat")
        .set("CompanyName", "goat")
        .set("OriginalFilename", "goat.exe")
        .set("InternalName", "goat")
        .set("LegalCopyright", "GPL-3.0-only; see LICENSE and third-party notices");
    if let Err(e) = r.compile() {
        // The program works without it, for those who build without the resource compiler.
        println!("cargo:warning=no icon: {e}");
    }
}
