use std::{env, path::PathBuf, process::Command};

fn run(command: &mut Command) {
    let status = command
        .status()
        .expect("Start a macOS build tool (install Command Line Tools if it is missing)");
    assert!(status.success(), "{command:?} failed: {status}");
}

fn main() {
    let out = PathBuf::from(env::var_os("OUT_DIR").expect("Cargo output directory"));
    let target_arch = env::var("CARGO_CFG_TARGET_ARCH").expect("Cargo target architecture");
    let arch = match target_arch.as_str() {
        "aarch64" => "arm64",
        "x86_64" => "x86_64",
        _ => panic!("PopBar needs a macOS target"),
    };
    for header in [
        "src/bar_lens.h",
        "src/glass.h",
        "src/popup_panel.h",
        "src/result_panel.h",
        "src/status_item.h",
    ] {
        println!("cargo:rerun-if-changed={header}");
    }
    let mut objects = Vec::new();
    for source in [
        "src/bar_lens.m",
        "src/borrow.m",
        "src/mac.m",
        "src/net.m",
        "src/popup_panel.m",
        "src/result_panel.m",
        "src/status_item.m",
    ] {
        println!("cargo:rerun-if-changed={source}");
        let object = out
            .join(source.trim_start_matches("src/"))
            .with_extension("o");
        run(Command::new("xcrun")
            .args([
                "--sdk",
                "macosx",
                "clang",
                "-arch",
                arch,
                "-fobjc-arc",
                "-O2",
                "-mmacosx-version-min=11.0",
                "-c",
                source,
                "-o",
            ])
            .arg(&object));
        objects.push(object);
    }
    run(Command::new("xcrun")
        .args(["libtool", "-static", "-o"])
        .arg(out.join("libpopbar_mac.a"))
        .args(objects));
    println!("cargo:rustc-link-search=native={}", out.display());
    println!("cargo:rustc-link-lib=static=popbar_mac");
    for framework in [
        "AppKit",
        "ApplicationServices",
        "Carbon",
        "Foundation",
        "QuartzCore",
        "Security",
        "ServiceManagement",
    ] {
        println!("cargo:rustc-link-lib=framework={framework}");
    }
}
