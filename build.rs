fn main() {
    #[cfg(target_os = "macos")]
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("macos") {
        println!("cargo:rerun-if-changed=native/macos");
        cc::Build::new()
            .files(["native/macos/app.m", "native/macos/picker.m"])
            .flag("-fobjc-arc")
            .flag("-fblocks")
            .compile("gifnotjif_mac");
        for framework in ["AppKit", "CoreMedia", "CoreGraphics", "ScreenCaptureKit"] {
            println!("cargo:rustc-link-lib=framework={framework}");
        }
    }
}
