//! Windows build script for `nexus-ui`.
//!
//! 1. Sets `/DEPENDENTLOADFLAG:0x800` on Windows MSVC targets.
//! 2. Embeds `assets/nexus-icon.ico` as the icon resource of `nexus-monitor.exe`
//!    and `nexus-gui.exe` using Windows SDK `rc.exe` (no external build crates).
//!    Fails closed in `release` builds so Windows releases never ship without an
//!    embedded icon.

use std::path::{Path, PathBuf};
use std::process::Command;

fn main() {
    let manifest = PathBuf::from(std::env::var_os("CARGO_MANIFEST_DIR").expect("cargo sets it"));
    let icon = manifest.join("assets/nexus-icon.ico");
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed={}", icon.display());
    println!("cargo:rerun-if-env-changed=RC");
    println!("cargo:rerun-if-env-changed=PATH");
    println!("cargo:rerun-if-env-changed=ProgramFiles(x86)");
    println!("cargo:rerun-if-env-changed=HOST");
    println!("cargo:rerun-if-env-changed=PROFILE");

    let target_os = std::env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    let target_env = std::env::var("CARGO_CFG_TARGET_ENV").unwrap_or_default();
    if target_os != "windows" {
        return;
    }
    if target_env != "msvc" {
        println!("cargo:warning=nexus-monitor.exe icon not embedded: only MSVC target is wired");
        return;
    }

    println!("cargo:rustc-link-arg=/DEPENDENTLOADFLAG:0x800");

    let out = PathBuf::from(std::env::var_os("OUT_DIR").expect("cargo sets it"));
    match compile_icon_res(&icon, &out) {
        Ok(res) => {
            println!("cargo:rustc-link-arg-bin=nexus-monitor={}", res.display());
            println!("cargo:rustc-link-arg-bin=nexus-gui={}", res.display());
        }
        Err(why) if std::env::var("PROFILE").is_ok_and(|p| p == "release") => {
            panic!("nexus-ui Windows icon not embedded in a release build: {why}");
        }
        Err(why) => println!("cargo:warning=nexus-ui Windows icon not embedded: {why}"),
    }
}

fn compile_icon_res(icon: &Path, out: &Path) -> Result<PathBuf, String> {
    let icon = icon
        .canonicalize()
        .map_err(|e| format!("cannot read {}: {e}", icon.display()))?;
    let raw = icon.to_string_lossy();
    let clean = raw.strip_prefix(r"\\?\").unwrap_or(&raw);
    let quoted = clean.replace('\\', "\\\\");
    let script = out.join("nexus-icon.rc");
    std::fs::write(&script, format!("1 ICON \"{quoted}\"\n"))
        .map_err(|e| format!("cannot write {}: {e}", script.display()))?;
    let res = out.join("nexus-icon.res");
    let rc = rc_exe().ok_or("no rc.exe in RC, PATH, or Windows Kits 10")?;
    let status = Command::new(&rc)
        .arg("/nologo")
        .arg("/fo")
        .arg(&res)
        .arg(&script)
        .status()
        .map_err(|e| format!("cannot run {}: {e}", rc.display()))?;
    if !status.success() {
        return Err(format!("{} exited with {status}", rc.display()));
    }
    Ok(res)
}

fn rc_exe() -> Option<PathBuf> {
    if let Some(rc) = std::env::var_os("RC").map(PathBuf::from) {
        return Some(rc);
    }
    if let Some(found) = std::env::var_os("PATH").and_then(|path| {
        std::env::split_paths(&path)
            .map(|dir| dir.join("rc.exe"))
            .find(|rc| rc.is_file())
    }) {
        return Some(found);
    }
    let host = std::env::var("HOST").unwrap_or_default();
    let arch = if host.starts_with("aarch64") {
        "arm64"
    } else if host.starts_with("i686") || host.starts_with("i586") {
        "x86"
    } else {
        "x64"
    };
    let kits = PathBuf::from(
        std::env::var_os("ProgramFiles(x86)").unwrap_or_else(|| "C:\\Program Files (x86)".into()),
    )
    .join("Windows Kits\\10\\bin");
    let mut versions: Vec<PathBuf> = std::fs::read_dir(&kits)
        .ok()?
        .filter_map(|e| e.ok().map(|e| e.path().join(arch).join("rc.exe")))
        .filter(|rc| rc.is_file())
        .collect();
    versions.sort();
    versions.pop()
}
