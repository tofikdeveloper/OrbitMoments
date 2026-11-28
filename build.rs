fn main() {
    println!("cargo:rerun-if-changed=assets/icon.ico");
    println!("cargo:rerun-if-changed=build.rs");
    if std::env::var("CARGO_CFG_TARGET_OS").unwrap_or_default() == "windows" && std::path::Path::new("assets/icon.ico").exists() {
        let version = std::env::var("CARGO_PKG_VERSION").unwrap();
        winresource::WindowsResource::new()
            .set_icon("assets/icon.ico")
            .set("ProductName", "Orbit Moments")
            .set("FileDescription", "Orbit Moments")
            .set("CompanyName", "Orbit")
            .set("InternalName", "OrbitMoments")
            .set("OriginalFilename", "OrbitMoments.exe")
            .set("ProductVersion", &version)
            .set("LegalCopyright", "© Orbit Moments. MIT License.")
            .compile()
            .expect("Windows resources");
    }
}
