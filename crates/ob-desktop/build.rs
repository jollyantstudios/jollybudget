//! On Windows, gives `jolly-budget-desktop.exe` its icon and version details, so Explorer, the taskbar
//! and the installer show Jolly Budget rather than a blank program.

fn main() {
    build_local_help();
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("macos") {
        println!("cargo:rerun-if-changed=src/macos_documents.m");
        println!("cargo:rustc-link-lib=framework=AppKit");
        cc::Build::new()
            .file("src/macos_documents.m")
            .flag("-fobjc-arc")
            .compile("jolly_budget_macos_documents");
    }
    println!("cargo:rerun-if-changed=assets/jolly-budget.ico");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let mut resource = winresource::WindowsResource::new();
    resource
        .set_icon("assets/jolly-budget.ico")
        .set("ProductName", "Jolly Budget")
        .set("FileDescription", "Jolly Budget")
        .set("CompanyName", "Jolly Ant team")
        .set(
            "LegalCopyright",
            "Copyright 2026 Jolly Ant team and Jolly Budget contributors",
        )
        .set("OriginalFilename", "jolly-budget-desktop.exe");
    resource
        .compile()
        .expect("embed the icon and version information in jolly-budget-desktop.exe");
}

fn build_local_help() {
    use std::{env, fs, path::PathBuf, process::Command};

    let root = PathBuf::from(env::var_os("CARGO_MANIFEST_DIR").unwrap()).join("../..");
    for path in [
        "documentation/en",
        "documentation/build",
        "documentation/assets",
        "scripts/build-documentation.py",
        "target/jolly-budget-help.zip",
    ] {
        println!("cargo:rerun-if-changed={}", root.join(path).display());
    }
    let packaged = root.join("target/jolly-budget-help.zip");
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    let guide = out.join("help-pages");
    let archive = out.join("jolly-budget-help.zip");
    if guide.exists() {
        fs::remove_dir_all(&guide).expect("remove the previous generated guide");
    }
    let version = format!("desktop-v{}", env::var("CARGO_PKG_VERSION").unwrap());
    let status = Command::new("python3")
        .arg(root.join("scripts/build-documentation.py"))
        .arg(&guide)
        .arg("--version")
        .arg(version)
        .arg("--archive")
        .arg(&archive)
        .status();
    if matches!(status, Ok(status) if status.success()) {
        return;
    }
    if packaged.is_file() {
        fs::copy(packaged, archive).expect("embed the packaged desktop guide");
    } else {
        fs::write(archive, []).expect("write the empty help fallback");
        println!("cargo:warning=Local Help needs Python and Pandoc, or a packaged help ZIP.");
    }
}
