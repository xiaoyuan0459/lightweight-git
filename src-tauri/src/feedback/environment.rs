use std::process::Command;

pub(super) struct Environment {
    pub version: &'static str,
    pub os: &'static str,
    pub system: String,
    pub git: String,
    pub webview: String,
}

fn numeric_version(input: &str) -> Option<String> {
    let parts: Vec<_> = input.split('.').collect();
    if !(2..=4).contains(&parts.len())
        || parts
            .iter()
            .any(|p| p.is_empty() || p.len() > 5 || !p.bytes().all(|b| b.is_ascii_digit()))
    {
        return None;
    }
    Some(input.to_owned())
}

fn git_version(input: &str) -> Option<String> {
    let version = input.trim().strip_prefix("git version ")?;
    let core = version.split_once(".windows.").map_or(version, |(v, _)| v);
    numeric_version(core.split_ascii_whitespace().next()?)
}

fn query(program: &str, arg: &str) -> Option<String> {
    let mut cmd = Command::new(program);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000);
    }
    let out = cmd.arg(arg).output().ok()?;
    if !out.status.success() || out.stdout.len() > 256 {
        return None;
    }
    String::from_utf8(out.stdout).ok()
}

fn system_version() -> String {
    #[cfg(windows)]
    {
        let os = windows_version::OsVersion::current();
        format!("{}.{}.{}", os.major, os.minor, os.build)
    }
    #[cfg(target_os = "macos")]
    {
        query("/usr/bin/sw_vers", "-productVersion")
            .and_then(|s| numeric_version(s.trim()))
            .unwrap_or_default()
    }
    #[cfg(target_os = "linux")]
    {
        query("uname", "-r")
            .and_then(|s| numeric_version(s.trim().split('-').next()?))
            .map(|v| format!("kernel {v}"))
            .unwrap_or_default()
    }
    #[cfg(not(any(windows, target_os = "macos", target_os = "linux")))]
    String::new()
}

impl Environment {
    pub fn detect() -> Self {
        let os = match std::env::consts::OS {
            "windows" => "Windows",
            "macos" => "macOS",
            "linux" => "Linux",
            _ => "其他",
        };
        let git = query("git", "--version")
            .and_then(|s| git_version(&s))
            .unwrap_or_else(|| "unknown".into());
        let webview = tauri::webview_version()
            .ok()
            .and_then(|s| numeric_version(s.trim()))
            .unwrap_or_else(|| "unknown".into());
        Self {
            version: env!("CARGO_PKG_VERSION"),
            os,
            system: system_version(),
            git,
            webview,
        }
    }

    pub fn description(&self) -> String {
        let build = if cfg!(debug_assertions) { "debug" } else { "release" };
        let cores = match std::thread::available_parallelism().map(|n| n.get()) {
            Ok(1..=4) => "1-4",
            Ok(5..=8) => "5-8",
            Ok(9..=16) => "9-16",
            Ok(_) => "17+",
            Err(_) => "unknown",
        };
        format!(
            "Lightweight Git {} ({build})\nOS: {} {}\nCPU: {} ({cores} logical)\nGit: {}\nWebView: {}",
            self.version,
            self.os,
            self.system,
            std::env::consts::ARCH,
            self.git,
            self.webview
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions_discard_vendor_identity_or_malformed_output() {
        assert_eq!(git_version("git version 2.56.1.windows.1\n").as_deref(), Some("2.56.1"));
        assert_eq!(
            git_version("git version 2.44.0 (custom private@example.invalid)").as_deref(),
            Some("2.44.0")
        );
        assert_eq!(git_version("git version 2.44.0-private"), None);
        assert_eq!(numeric_version("123.456.7.8\n/private"), None);
        assert_eq!(numeric_version("1.2.123456789012"), None);
    }
}
