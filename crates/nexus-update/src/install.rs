use std::path::{Path, PathBuf};

/// Inno Setup AppId uninstall key name.
pub const INNO_UNINSTALL_KEY: &str = "{B7C3A2E1-9F5D-4D8A-A1B2-C3D4E5F60001}_is1";
const UNINSTALL_ROOT: &str = r"Software\Microsoft\Windows\CurrentVersion\Uninstall";

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InstallKind {
    WindowsInno,
    WindowsPortable,
    MacApp { bundle: PathBuf },
    LinuxAppImage { path: PathBuf },
    LinuxManaged,
    LinuxPortable,
    Unknown,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TargetOs {
    Windows,
    MacOs,
    Linux,
    Other,
}

impl TargetOs {
    pub fn current() -> Self {
        if cfg!(windows) {
            Self::Windows
        } else if cfg!(target_os = "macos") {
            Self::MacOs
        } else if cfg!(target_os = "linux") {
            Self::Linux
        } else {
            Self::Other
        }
    }
}

#[derive(Debug, Clone)]
pub struct DetectInput {
    pub os: TargetOs,
    pub exe: PathBuf,
    /// Value of the `APPIMAGE` env var, if set and non-empty.
    pub appimage: Option<String>,
    /// `unins000.exe` exists next to the exe.
    pub has_unins000: bool,
    /// The Inno uninstall registry key exists (HKLM or HKCU).
    pub has_inno_registry: bool,
}

/// Pure install-kind detection.
pub fn detect(input: DetectInput) -> InstallKind {
    match input.os {
        TargetOs::Windows => {
            if input.has_unins000 && input.has_inno_registry {
                InstallKind::WindowsInno
            } else {
                InstallKind::WindowsPortable
            }
        }
        TargetOs::MacOs => mac_bundle(&input.exe)
            .map(|bundle| InstallKind::MacApp { bundle })
            .unwrap_or(InstallKind::Unknown),
        TargetOs::Linux => match input.appimage.filter(|s| !s.is_empty()) {
            Some(p) => InstallKind::LinuxAppImage {
                path: PathBuf::from(p),
            },
            None if input.exe.starts_with("/usr/") => InstallKind::LinuxManaged,
            None => InstallKind::LinuxPortable,
        },
        TargetOs::Other => InstallKind::Unknown,
    }
}

/// `X.app/Contents/MacOS/exe` -> `X.app`.
fn mac_bundle(exe: &Path) -> Option<PathBuf> {
    let macos = exe.parent()?;
    let contents = macos.parent()?;
    let bundle = contents.parent()?;
    let is_app = bundle
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("app"));
    (macos.file_name()? == "MacOS" && contents.file_name()? == "Contents" && is_app)
        .then(|| bundle.to_path_buf())
}

/// Gather real inputs for this process and detect.
pub fn detect_current() -> InstallKind {
    let exe = std::env::current_exe().unwrap_or_default();
    let has_unins000 = exe
        .parent()
        .is_some_and(|d| d.join("unins000.exe").is_file());
    detect(DetectInput {
        os: TargetOs::current(),
        appimage: std::env::var("APPIMAGE").ok(),
        has_unins000,
        has_inno_registry: inno_registry_present(),
        exe,
    })
}

#[cfg(windows)]
fn inno_registry_present() -> bool {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    ["HKLM", "HKCU"].iter().any(|hive| {
        std::process::Command::new("reg")
            .args([
                "query",
                &format!(r"{hive}\{UNINSTALL_ROOT}\{INNO_UNINSTALL_KEY}"),
            ])
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .creation_flags(CREATE_NO_WINDOW)
            .status()
            .is_ok_and(|s| s.success())
    })
}

#[cfg(not(windows))]
fn inno_registry_present() -> bool {
    let _ = UNINSTALL_ROOT;
    false
}

/// Feed asset key for this install. `arch` is `x86_64` or `aarch64`.
/// `None` means no self-update (notice only).
pub fn asset_key(kind: &InstallKind, arch: &str) -> Option<&'static str> {
    let key = match (kind, arch) {
        (InstallKind::WindowsInno, "x86_64") => "windows-x86_64-installer",
        (InstallKind::WindowsInno, "aarch64") => "windows-aarch64-installer",
        (InstallKind::WindowsPortable, "x86_64") => "windows-x86_64-portable2",
        (InstallKind::WindowsPortable, "aarch64") => "windows-aarch64-portable2",
        (InstallKind::MacApp { .. }, "aarch64") => "macos-aarch64-app",
        (InstallKind::MacApp { .. }, "x86_64") => "macos-x86_64-app",
        (InstallKind::LinuxAppImage { .. }, "x86_64") => "linux-x86_64-appimage",
        (InstallKind::LinuxPortable, "x86_64") => "linux-x86_64-portable2",
        (InstallKind::LinuxPortable, "aarch64") => "linux-aarch64-portable2",
        _ => return None,
    };
    Some(key)
}

/// Asset key for the running process.
pub fn current_asset_key(kind: &InstallKind) -> Option<&'static str> {
    asset_key(kind, std::env::consts::ARCH)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn input(os: TargetOs, exe: &str) -> DetectInput {
        DetectInput {
            os,
            exe: exe.into(),
            appimage: None,
            has_unins000: false,
            has_inno_registry: false,
        }
    }

    #[test]
    fn windows_table() {
        let exe = r"C:\Program Files\Nexus\nexus.exe";
        for (unins, reg, want) in [
            (true, true, InstallKind::WindowsInno),
            (true, false, InstallKind::WindowsPortable),
            (false, true, InstallKind::WindowsPortable),
            (false, false, InstallKind::WindowsPortable),
        ] {
            let mut i = input(TargetOs::Windows, exe);
            i.has_unins000 = unins;
            i.has_inno_registry = reg;
            assert_eq!(detect(i), want, "unins={unins} reg={reg}");
        }
    }

    #[test]
    fn macos_table() {
        assert_eq!(
            detect(input(
                TargetOs::MacOs,
                "/Applications/Nexus.app/Contents/MacOS/nexus"
            )),
            InstallKind::MacApp {
                bundle: "/Applications/Nexus.app".into()
            }
        );
        assert_eq!(
            detect(input(TargetOs::MacOs, "/usr/local/bin/nexus")),
            InstallKind::Unknown
        );
        assert_eq!(
            detect(input(
                TargetOs::MacOs,
                "/x/Nexus.app/Contents/Resources/nexus"
            )),
            InstallKind::Unknown
        );
    }

    #[test]
    fn linux_table() {
        let mut i = input(TargetOs::Linux, "/tmp/.mount_abc/usr/bin/nexus");
        i.appimage = Some("/home/u/Nexus.AppImage".into());
        assert_eq!(
            detect(i),
            InstallKind::LinuxAppImage {
                path: "/home/u/Nexus.AppImage".into()
            }
        );
        assert_eq!(
            detect(input(TargetOs::Linux, "/usr/bin/nexus")),
            InstallKind::LinuxManaged
        );
        assert_eq!(
            detect(input(TargetOs::Linux, "/opt/nexus/nexus")),
            InstallKind::LinuxPortable
        );
        let mut empty = input(TargetOs::Linux, "/home/u/nexus/nexus");
        empty.appimage = Some(String::new());
        assert_eq!(detect(empty), InstallKind::LinuxPortable);
    }

    #[test]
    fn asset_keys() {
        assert_eq!(
            asset_key(&InstallKind::WindowsInno, "x86_64"),
            Some("windows-x86_64-installer")
        );
        for (kind, arch, want) in [
            (
                InstallKind::LinuxPortable,
                "x86_64",
                "linux-x86_64-portable2",
            ),
            (
                InstallKind::LinuxPortable,
                "aarch64",
                "linux-aarch64-portable2",
            ),
            (
                InstallKind::WindowsPortable,
                "x86_64",
                "windows-x86_64-portable2",
            ),
            (
                InstallKind::WindowsPortable,
                "aarch64",
                "windows-aarch64-portable2",
            ),
        ] {
            assert_eq!(asset_key(&kind, arch), Some(want));
        }
        // v0.9.0 portable keys are fenced off: never an asset key again.
        let fenced = include_str!("../../../packaging/feed-exclude-keys.txt");
        for line in fenced
            .lines()
            .filter(|l| !l.starts_with('#') && !l.is_empty())
        {
            for kind in [InstallKind::LinuxPortable, InstallKind::WindowsPortable] {
                for arch in ["x86_64", "aarch64"] {
                    assert_ne!(asset_key(&kind, arch), Some(line.trim()));
                }
            }
        }
        assert_eq!(asset_key(&InstallKind::LinuxManaged, "x86_64"), None);
        assert_eq!(asset_key(&InstallKind::Unknown, "x86_64"), None);
        let ai = InstallKind::LinuxAppImage { path: "/a".into() };
        assert_eq!(asset_key(&ai, "aarch64"), None);
    }
}
