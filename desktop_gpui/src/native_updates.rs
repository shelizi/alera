//! Manual GPUI preview discovery. The Classic signed update channel cannot
//! install Native packages, and final-link kits are not completed executables.
use serde_json::Value;
use std::{io::{self, Read}, path::{Path, PathBuf}, process::Stdio};

pub const RELEASES_PAGE: &str = "https://github.com/shelizi/alera/releases";
pub const PREVIEW_RUNS_PAGE: &str = "https://github.com/shelizi/alera/actions";
const RELEASES_API: &str = "https://api.github.com/repos/shelizi/alera/releases?per_page=20";
const MAX_BYTES: u64 = 2 * 1024 * 1024;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum InstalledBuild {
    Preview(String),
    FinalLink(String),
    Development,
}

fn safe_version(value: &str) -> bool {
    !value.is_empty() && value.len() <= 64 && value.as_bytes()[0].is_ascii_alphanumeric()
        && value.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'))
}

fn small_json(path: &Path) -> Option<Value> {
    let file = std::fs::File::open(path).ok()?;
    let mut bytes = Vec::new();
    file.take(64 * 1024 + 1).read_to_end(&mut bytes).ok()?;
    if bytes.len() > 64 * 1024 { return None; }
    serde_json::from_slice(bytes.strip_prefix(&[0xef, 0xbb, 0xbf]).unwrap_or(&bytes)).ok()
}

pub fn installed_build_in(directory: &Path) -> InstalledBuild {
    if let Some(value) = small_json(&directory.join("edition.json")) {
        if value["product"] == "Alera Native" && value["channel"] == "native-preview"
            && value["appId"] == crate::edition::NATIVE_WINDOWS_APP_ID
            && value["executable"] == "AleraNative.exe" {
            if let Some(version) = value["version"].as_str().filter(|v| safe_version(v)) {
                return InstalledBuild::Preview(version.to_owned());
            }
        }
    }
    if let Some(value) = small_json(&directory.join("kit-manifest.json")) {
        if value["product"] == "Alera Native" && value["requiresFinalLink"] == true {
            if let Some(version) = value["version"].as_str().filter(|v| safe_version(v) && v.starts_with("gpui-")) {
                return InstalledBuild::FinalLink(version.to_owned());
            }
        }
    }
    InstalledBuild::Development
}

pub fn installed_build() -> InstalledBuild {
    std::env::current_exe().ok().and_then(|path| path.parent().map(installed_build_in))
        .unwrap_or(InstalledBuild::Development)
}

impl InstalledBuild {
    pub fn label(&self) -> String {
        match self {
            Self::Preview(version) => format!("GPUI preview {version}"),
            Self::FinalLink(version) => format!("GPUI final-link build {version}"),
            Self::Development => format!("GPUI development build ({})", env!("CARGO_PKG_VERSION")),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PreviewRelease {
    pub version: String,
    pub page: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CheckResult {
    NoPreview,
    Same(PreviewRelease),
    Newer(PreviewRelease),
    Different(PreviewRelease),
    Older(PreviewRelease),
}

fn preview_version(name: &str) -> Option<&str> {
    let version = name.strip_prefix("AleraNative-")?.strip_suffix("-windows-x64-preview.zip")?;
    safe_version(version).then_some(version)
}

fn version_tuple(value: &str) -> Option<[u64; 3]> {
    let parts: Vec<&str> = value.split('.').collect();
    if parts.len() != 3 || parts.iter().any(|p| p.is_empty() || !p.bytes().all(|b| b.is_ascii_digit())) { return None; }
    Some([parts[0].parse().ok()?, parts[1].parse().ok()?, parts[2].parse().ok()?])
}

pub fn parse_releases(payload: &Value, installed: &InstalledBuild) -> io::Result<CheckResult> {
    let releases = payload.as_array().ok_or_else(|| io::Error::other("Invalid releases response"))?;
    for release in releases {
        if release["draft"] != false { continue; }
        let Some(tag) = release["tag_name"].as_str().filter(|tag| safe_version(tag)) else { continue; };
        let Some(assets) = release["assets"].as_array() else { continue; };
        for asset in assets {
            let Some(name) = asset["name"].as_str() else { continue; };
            let Some(version) = preview_version(name) else { continue; };
            if asset["state"] != "uploaded" || !asset["size"].as_u64().is_some_and(|size| size > 0) { continue; }
            let checksum = format!("{name}.sha256");
            if !assets.iter().any(|a| a["name"] == checksum && a["state"] == "uploaded"
                && a["size"].as_u64().is_some_and(|size| size > 0)) { continue; }
            let candidate = PreviewRelease { version: version.into(), page: format!("{RELEASES_PAGE}/tag/{tag}") };
            return Ok(match installed {
                InstalledBuild::Preview(current) if current == version => CheckResult::Same(candidate),
                InstalledBuild::Preview(current) => match (version_tuple(current), version_tuple(version)) {
                    (Some(a), Some(b)) if b > a => CheckResult::Newer(candidate),
                    (Some(a), Some(b)) if b < a => CheckResult::Older(candidate),
                    (Some(_), Some(_)) => CheckResult::Same(candidate),
                    _ => CheckResult::Different(candidate),
                },
                InstalledBuild::FinalLink(current) if current.strip_prefix("gpui-") == Some(version) => CheckResult::Same(candidate),
                _ => CheckResult::Different(candidate),
            });
        }
    }
    Ok(CheckResult::NoPreview)
}

pub fn network_disabled() -> bool {
    std::env::var("ALERA_DISABLE_UPDATE_CHECKS").as_deref() == Ok("1")
}

pub fn supported() -> bool { cfg!(all(windows, target_arch = "x86_64")) }

pub fn check(installed: &InstalledBuild) -> io::Result<CheckResult> {
    if network_disabled() || !supported() {
        return Err(io::Error::other("Preview discovery disabled or unsupported"));
    }
    // Windows ships curl.exe. Use the OS copy, not an executable from the
    // workspace or PATH. Never send authentication, follow redirects, use a
    // curl config file, or download executable content.
    let executable = std::env::var_os("SystemRoot").map(PathBuf::from)
        .ok_or_else(|| io::Error::other("System curl unavailable"))?.join("System32").join("curl.exe");
    let mut child = alera_core::child_process::windowless_command(&executable)
        .args(["-q", "--fail", "--silent", "--proto", "=https", "--connect-timeout", "5",
            "--max-time", "12", "--max-filesize", "2097152",
            "--header", "Accept: application/vnd.github+json", "--header", "User-Agent: Alera-Native-Preview",
            "--url", RELEASES_API])
        .stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn()?;
    let mut bytes = Vec::new();
    let read = child.stdout.take().ok_or_else(|| io::Error::other("Preview check pipe missing"))?
        .take(MAX_BYTES + 1).read_to_end(&mut bytes);
    if read.is_err() || bytes.len() as u64 > MAX_BYTES {
        let _ = child.kill();
        let _ = child.wait();
        return Err(io::Error::other("Preview response unavailable or too large"));
    }
    if !child.wait()?.success() {
        return Err(io::Error::other("GitHub preview check failed"));
    }
    let payload = serde_json::from_slice(&bytes).map_err(io::Error::other)?;
    parse_releases(&payload, installed)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn release(tag: &str, name: &str, checksum: bool) -> Value {
        let mut assets = vec![json!({"name":name,"size":1024,"state":"uploaded"})];
        if checksum {
            assets.push(json!({"name":format!("{name}.sha256"),"size":80,"state":"uploaded"}));
        }
        json!({"tag_name":tag,"draft":false,"assets":assets,"html_url":"https://wrong.example/"})
    }

    #[test]
    fn only_completed_native_previews_with_checksum_are_candidates() {
        let response = json!([
            release("v99.0.0","alera-99.0.0-windows-x64.zip", true),
            release("v98.0.0","AleraNative-Final-Link-Kit-abcdef123456.zip", true),
            release("v97.0.0","AleraNative-97.0.0-windows-x64-preview.zip", false),
            release("v3.0.0","AleraNative-3.0.0-windows-x64-preview.zip", true)
        ]);
        let candidate = PreviewRelease { version:"3.0.0".into(), page:format!("{RELEASES_PAGE}/tag/v3.0.0") };
        assert_eq!(parse_releases(&response,&InstalledBuild::Preview("2.9.0".into())).unwrap(),CheckResult::Newer(candidate.clone()));
        assert_eq!(parse_releases(&response,&InstalledBuild::Preview("3.0.0".into())).unwrap(),CheckResult::Same(candidate.clone()));
        assert_eq!(parse_releases(&response,&InstalledBuild::Preview("4.0.0".into())).unwrap(),CheckResult::Older(candidate.clone()));
        assert_eq!(parse_releases(&response,&InstalledBuild::FinalLink("gpui-abcdef123456".into())).unwrap(),CheckResult::Different(candidate));
    }

    #[test]
    fn no_native_asset_is_not_up_to_date_claim() {
        assert_eq!(parse_releases(&json!([release("v1.0.0","alera-1.0.0-windows-x64.zip",true)]), &InstalledBuild::Development).unwrap(),CheckResult::NoPreview);
        assert!(parse_releases(&json!({"message":"rate limited"}),&InstalledBuild::Development).is_err());
    }

    #[test]
    fn identifies_packaged_native_metadata_with_bom_and_final_link() {
        let dir = tempfile::tempdir().unwrap();
        let manifest = dir.path().join("edition.json");
        let mut bytes = vec![0xef,0xbb,0xbf];
        bytes.extend(serde_json::to_vec(&json!({"product":"Alera Native","appId":"dev.leynier.alera.native","channel":"native-preview","executable":"AleraNative.exe","version":"1.2.3"})).unwrap());
        std::fs::write(&manifest,bytes).unwrap();
        assert_eq!(installed_build_in(dir.path()),InstalledBuild::Preview("1.2.3".into()));
        std::fs::remove_file(&manifest).unwrap();
        std::fs::write(dir.path().join("kit-manifest.json"),br#"{"product":"Alera Native","requiresFinalLink":true,"version":"gpui-abcdef123456"}"#).unwrap();
        assert_eq!(installed_build_in(dir.path()),InstalledBuild::FinalLink("gpui-abcdef123456".into()));
    }
}
