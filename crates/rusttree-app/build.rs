fn main() {
    println!("cargo:rerun-if-changed=assets/icon.ico");
    // The icon and version that Explorer, the taskbar and the installer show.
    #[cfg(windows)]
    winresource::WindowsResource::new()
        .set_icon("assets/icon.ico")
        .set("ProductName", "RustTree")
        .set("FileDescription", "RustTree")
        .compile()
        .expect("embed the app icon");
}
