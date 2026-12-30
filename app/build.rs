fn main() {
    // the frontend may not be built yet on a fresh clone; tauri-build needs the folder to exist
    let dist = std::path::Path::new("../ui/dist");
    if !dist.exists() {
        let _ = std::fs::create_dir_all(dist);
        let _ =
            std::fs::write(dist.join("index.html"), "<!doctype html><title>StinStudio</title><p>Run <code>pnpm --dir ui build</code>.</p>");
    }
    // macOS: ONNX Runtime's prebuilt static library (stems, pitch) calls `__isPlatformVersionAtLeast`
    // (what `@available` compiles to), which lives in clang's runtime; rustc links without it.
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("macos") {
        println!("cargo:rerun-if-changed=src/local_speech_macos.m");
        let dir = std::path::PathBuf::from(std::env::var_os("OUT_DIR").expect("OUT_DIR"));
        println!("cargo:rerun-if-changed=src/local_assistant_macos.swift");
        let assistant = dir.join("studio-assistant-local");
        // The optional model helper targets the OS that includes FoundationModels.
        // Older Macs and builders without the Swift SDK keep the local command engine.
        let target = if std::env::var("CARGO_CFG_TARGET_ARCH").as_deref() == Ok("aarch64") {
            "arm64-apple-macosx26.0"
        } else {
            "x86_64-apple-macosx26.0"
        };
        let built = std::process::Command::new("xcrun")
            .args(["swiftc", "-O", "-parse-as-library", "-target", target, "src/local_assistant_macos.swift", "-o"])
            .arg(&assistant)
            .status()
            .is_ok_and(|s| s.success());
        if !built {
            std::fs::write(&assistant, []).expect("write unavailable assistant marker");
            println!("cargo:warning=On-device studio assistant unavailable on this SDK");
        }
        let obj = dir.join("local_speech_macos.o");
        let lib = dir.join("liblocal_speech_macos.a");
        let arch = match std::env::var("CARGO_CFG_TARGET_ARCH").as_deref() {
            Ok("aarch64") => "arm64",
            _ => "x86_64",
        };
        let ok = std::process::Command::new("xcrun")
            .args(["clang", "-arch", arch, "-mmacosx-version-min=13.4", "-fobjc-arc", "-c", "src/local_speech_macos.m", "-o"])
            .arg(&obj)
            .status()
            .expect("compile local speech");
        assert!(ok.success(), "local speech compile failed");
        let ok = std::process::Command::new("xcrun").args(["ar", "rcs"]).arg(&lib).arg(&obj).status().expect("archive local speech");
        assert!(ok.success(), "local speech archive failed");
        println!("cargo:rustc-link-search=native={}", dir.display());
        println!("cargo:rustc-link-lib=static=local_speech_macos");
        for f in ["Foundation", "Speech", "AVFoundation"] {
            println!("cargo:rustc-link-lib=framework={f}");
        }
        let out = std::process::Command::new("xcrun").args(["clang", "--print-runtime-dir"]).output();
        if let Some(o) = out.ok().filter(|o| o.status.success()) {
            let dir = String::from_utf8_lossy(&o.stdout).trim().to_string();
            println!("cargo:rustc-link-search=native={dir}");
            println!("cargo:rustc-link-lib=static=clang_rt.osx");
        }
    }
    tauri_build::build();
}
