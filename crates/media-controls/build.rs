fn main() {
    #[cfg(target_os = "macos")]
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("macos") {
        println!("cargo:rerun-if-changed=src/now_playing.m");
        cc::Build::new()
            .file("src/now_playing.m")
            .flag("-fobjc-arc")
            .flag("-fblocks")
            .compile("macindecode_now_playing");
        for framework in ["AppKit", "Foundation", "MediaPlayer"] {
            println!("cargo:rustc-link-lib=framework={framework}");
        }
    }
}
