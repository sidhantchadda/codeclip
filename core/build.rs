fn main() {
    println!("cargo:rerun-if-changed=src/tts/macos.m");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("macos") {
        cc::Build::new()
            .file("src/tts/macos.m")
            .flag("-fobjc-arc")
            .flag("-fblocks")
            .compile("codeclip_speech");
        println!("cargo:rustc-link-lib=framework=Foundation");
        println!("cargo:rustc-link-lib=framework=AVFAudio");
    }
}
