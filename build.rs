fn main() {
    println!("cargo:rerun-if-changed=src/dialog.m");
    if std::env::var_os("CARGO_FEATURE_PORTAL").is_none()
        || std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("macos")
    {
        return;
    }
    let arch = match std::env::var("TARGET").unwrap().as_str() {
        "aarch64-apple-darwin" => "arm64",
        "x86_64-apple-darwin" => "x86_64",
        _ => panic!("unsupported macOS architecture"),
    };
    let obj = format!("{}/dialog.o", std::env::var("OUT_DIR").unwrap());
    assert!(
        std::process::Command::new("xcrun")
            .args([
                "clang",
                "-arch",
                arch,
                "-mmacosx-version-min=11.0",
                "-fobjc-arc",
                "-Os",
                "-c",
                "src/dialog.m",
                "-o",
                &obj
            ])
            .status()
            .unwrap()
            .success()
    );
    println!("cargo:rustc-link-arg-bin=collab={obj}");
    println!("cargo:rustc-link-lib=framework=AppKit");
    println!("cargo:rustc-link-lib=framework=UserNotifications");
    println!("cargo:rustc-link-lib=objc");
}
