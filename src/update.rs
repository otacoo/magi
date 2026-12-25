//! Full-payload OTA updates from GitHub: the MAGI payload and BaseOS `.bosupd`.

#[cfg(target_os = "linux")]
use std::path::{Path, PathBuf};
use std::sync::mpsc::{channel, Receiver, Sender};
#[cfg(target_os = "linux")]
use std::time::Duration;

#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Phase {
    Checking,
    Downloading,
    Verifying,
    Extracting,
    Installing,
    Ready,
    UpToDate,
    Failed,
}

impl Phase {
    pub fn label(self) -> &'static str {
        match self {
            Phase::Checking => "CHECKING FOR UPDATES",
            Phase::Downloading => "DOWNLOADING PAYLOAD",
            Phase::Verifying => "VERIFYING CHECKSUM",
            Phase::Extracting => "UNPACKING PAYLOAD",
            Phase::Installing => "INSTALLING TO CARD",
            Phase::Ready => "UPDATE READY",
            Phase::UpToDate => "UP TO DATE",
            Phase::Failed => "UPDATE FAILED",
        }
    }

    pub fn active(self) -> bool {
        matches!(
            self,
            Phase::Checking
                | Phase::Downloading
                | Phase::Verifying
                | Phase::Extracting
                | Phase::Installing
        )
    }
}

#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
enum Msg {
    Progress(Phase, String, f32),
    Latest {
        magi: Option<String>,
        baseos: Option<String>,
    },
    Ready,
    UpToDate,
    Failed(String),
}

pub struct Update {
    pub phase: Phase,
    pub latest: String,
    pub baseos_current: String,
    pub baseos_latest: String,
    pub detail: String,
    pub progress: f32,
    rx: Receiver<Msg>,
}

impl Update {
    pub fn start(panel: &str, current: &str) -> Self {
        let (tx, rx) = channel();
        let panel = panel.to_string();
        let current = current.to_string();
        let (baseos_current, baseos_target) = baseos_identity().unwrap_or_default();
        let current_for_thread = baseos_current.clone();
        std::thread::spawn(move || run(&tx, &panel, &current, &current_for_thread, &baseos_target));
        Self {
            phase: Phase::Checking,
            latest: String::new(),
            baseos_current,
            baseos_latest: String::new(),
            detail: "CONTACTING GITHUB".into(),
            progress: 0.02,
            rx,
        }
    }

    pub fn poll(&mut self) {
        while let Ok(msg) = self.rx.try_recv() {
            match msg {
                Msg::Progress(phase, detail, progress) => {
                    self.phase = phase;
                    self.detail = detail;
                    self.progress = progress;
                }
                Msg::Latest { magi, baseos } => {
                    if let Some(v) = magi {
                        self.latest = v;
                    }
                    if let Some(v) = baseos {
                        self.baseos_latest = v;
                    }
                }
                Msg::Ready => {
                    self.phase = Phase::Ready;
                    self.detail = "RESTART TO FINISH".into();
                    self.progress = 1.0;
                }
                Msg::UpToDate => {
                    self.phase = Phase::UpToDate;
                    self.detail = "NO NEW VERSION".into();
                    self.progress = 1.0;
                }
                Msg::Failed(e) => {
                    self.phase = Phase::Failed;
                    self.detail = e;
                    self.progress = 1.0;
                }
            }
        }
    }
}

#[cfg(target_os = "linux")]
const RELEASE: &str = "https://github.com/otacoo/magi/releases/latest/download";

#[cfg(target_os = "linux")]
const BASEOS_LATEST: &str = "https://github.com/pvaibhav/BaseOS/releases/latest";

#[cfg(target_os = "linux")]
const BASEOS_DOWNLOAD: &str = "https://github.com/pvaibhav/BaseOS/releases/download";

#[cfg(target_os = "linux")]
struct BaseOsUpdate {
    url: String,
    filename: String,
    version: String,
}

#[cfg(target_os = "linux")]
fn send(tx: &Sender<Msg>, phase: Phase, detail: &str, progress: f32) {
    let _ = tx.send(Msg::Progress(phase, detail.to_string(), progress));
}

fn run(tx: &Sender<Msg>, panel: &str, current: &str, baseos_current: &str, baseos_target: &str) {
    #[cfg(not(target_os = "linux"))]
    {
        let _ = (panel, current, baseos_current, baseos_target);
        let _ = tx.send(Msg::Failed("UPDATES NEED BASEOS".into()));
    }

    #[cfg(target_os = "linux")]
    {
        let root = Path::new("/tmp/magi-update");
        let _ = std::fs::remove_dir_all(root);
        if let Err(e) = std::fs::create_dir_all(root) {
            let _ = tx.send(Msg::Failed(format!("NO TEMP SPACE: {e}")));
            return;
        }

        let version_url = format!("{RELEASE}/version.txt");
        let latest = match curl_text(&version_url) {
            Ok(v) => v.trim().to_string(),
            Err(e) => {
                let _ = tx.send(Msg::Failed(e));
                return;
            }
        };
        let _ = tx.send(Msg::Latest {
            magi: Some(latest.clone()),
            baseos: None,
        });
        let magi_update = is_newer(&latest, current);

        let mut baseos_update = None;
        if !baseos_current.is_empty() && !baseos_target.is_empty() {
            let tag_url = match latest_release_url(BASEOS_LATEST) {
                Ok(v) => v,
                Err(e) => {
                    let _ = tx.send(Msg::Failed(e));
                    return;
                }
            };
            let Some(tag) = release_tag(&tag_url) else {
                let _ = tx.send(Msg::Failed("GITHUB UNREACHABLE".into()));
                return;
            };
            let version = tag.trim_start_matches('v').to_string();
            let _ = tx.send(Msg::Latest {
                magi: None,
                baseos: Some(version.clone()),
            });
            if is_newer(&version, baseos_current) {
                let filename = baseos_asset_name(baseos_target, &version);
                let url = format!("{BASEOS_DOWNLOAD}/{tag}/{filename}");
                baseos_update = Some(BaseOsUpdate {
                    url,
                    filename,
                    version,
                });
            }
        }

        if !magi_update && baseos_update.is_none() {
            let _ = tx.send(Msg::UpToDate);
            return;
        }

        if magi_update {
            let magi_end = if baseos_update.is_some() { 0.72 } else { 0.98 };
            let base = 0.06f32;
            let span = magi_end - base;
            let at = |f: f32| base + span * f;
            send(tx, Phase::Downloading, "FETCHING MAGI PAYLOAD", at(0.05));
            let zip_name = format!("magi-payload-{panel}.zip");
            let url = format!("{RELEASE}/{zip_name}");
            let zip = root.join(&zip_name);
            let total = content_length(&url).unwrap_or(0);
            let label = format!("MAGI {latest}");
            if let Err(e) = download(&url, &zip, total, tx, &label, at(0.05), at(0.55)) {
                let _ = tx.send(Msg::Failed(e));
                return;
            }

            send(tx, Phase::Verifying, "CHECKING SHA-256", at(0.58));
            let sums_url = format!("{RELEASE}/SHA256SUMS");
            let sums = match curl_text(&sums_url) {
                Ok(s) => s,
                Err(e) => {
                    let _ = tx.send(Msg::Failed(e));
                    return;
                }
            };
            if let Err(e) = verify_checksum(&zip, &zip_name, &sums) {
                let _ = tx.send(Msg::Failed(e));
                return;
            }

            send(tx, Phase::Extracting, "UNPACKING PAYLOAD", at(0.65));
            let stage = root.join("stage");
            let unzip = std::process::Command::new("unzip")
                .arg("-q")
                .arg("-o")
                .arg(&zip)
                .arg("-d")
                .arg(&stage)
                .status();
            if !unzip.map(|s| s.success()).unwrap_or(false) {
                let _ = tx.send(Msg::Failed("CANNOT UNPACK PAYLOAD".into()));
                return;
            }
            if !stage.join("System/frontend").is_file() {
                let _ = tx.send(Msg::Failed("PAYLOAD HAS NO FRONTEND".into()));
                return;
            }
            if let Err(e) = staged_version(&stage) {
                let _ = tx.send(Msg::Failed(e));
                return;
            }

            send(tx, Phase::Installing, "WRITING SYSTEM FILES", at(0.72));
            if let Err(e) = install(&stage, tx, at(0.72), magi_end) {
                let _ = tx.send(Msg::Failed(e));
                return;
            }
        }

        if let Some(b) = baseos_update {
            let (from, to) = if magi_update {
                (0.76, 0.98)
            } else {
                (0.08, 0.98)
            };
            send(
                tx,
                Phase::Downloading,
                &format!("FETCHING BASEOS {}", b.version),
                from,
            );
            let total = content_length(&b.url).unwrap_or(0);
            let temp = Path::new(".").join(format!(".{}.part", b.filename));
            let dest = Path::new(".").join(&b.filename);
            let _ = std::fs::remove_file(&temp);
            let label = format!("BASEOS {}", b.version);
            if let Err(e) = download(&b.url, &temp, total, tx, &label, from, to) {
                let _ = std::fs::remove_file(&temp);
                let _ = tx.send(Msg::Failed(e));
                return;
            }
            let got = std::fs::metadata(&temp).map(|m| m.len()).unwrap_or(0);
            if got == 0 || (total > 0 && got != total) {
                let _ = std::fs::remove_file(&temp);
                let _ = tx.send(Msg::Failed("BASEOS DOWNLOAD INCOMPLETE".into()));
                return;
            }
            if let Err(e) = install_baseos_payload(&temp, &dest) {
                let _ = std::fs::remove_file(&temp);
                crate::util::log(&format!("update: baseos payload write: {e}"));
                let _ = tx.send(Msg::Failed("BASEOS WRITE FAILED".into()));
                return;
            }
            let _ = std::process::Command::new("sync").status();
        }

        let _ = std::fs::remove_dir_all(root);
        let _ = tx.send(Msg::Ready);
    }
}

fn baseos_identity() -> Option<(String, String)> {
    #[cfg(target_os = "linux")]
    {
        let text = std::fs::read_to_string("/etc/baseos-release").ok()?;
        let version = crate::util::release_value(&text, &["BASEOS_VERSION", "VERSION"])
            .map(|v| v.trim().trim_start_matches('v').to_string())
            .filter(|v| !v.is_empty())?;
        let target = crate::util::release_value(&text, &["BASEOS_TARGET"])
            .map(|v| v.trim().to_string())
            .filter(|v| !v.is_empty())
            .unwrap_or_else(|| crate::device::detect().baseos_target().to_string());
        Some((version, target))
    }
    #[cfg(not(target_os = "linux"))]
    {
        None
    }
}

#[cfg(target_os = "linux")]
fn latest_release_url(url: &str) -> Result<String, String> {
    let out = std::process::Command::new("curl")
        .args([
            "-fsS",
            "--connect-timeout",
            "10",
            "--max-time",
            "30",
            "-o",
            "/dev/null",
            "-w",
            "%{redirect_url}",
            url,
        ])
        .output()
        .map_err(|_| "CURL IS MISSING".to_string())?;
    if !out.status.success() {
        return Err("GITHUB UNREACHABLE".into());
    }
    let url = String::from_utf8_lossy(&out.stdout).trim().to_string();
    if url.is_empty() {
        Err("GITHUB UNREACHABLE".into())
    } else {
        Ok(url)
    }
}

#[cfg(any(target_os = "linux", test))]
fn release_tag(url: &str) -> Option<String> {
    let tag = url.trim().trim_end_matches('/').rsplit('/').next()?;
    (!tag.is_empty()).then(|| tag.to_string())
}

#[cfg(any(target_os = "linux", test))]
fn baseos_asset_name(target: &str, version: &str) -> String {
    format!("baseos-{target}-{version}.bosupd")
}

#[cfg(target_os = "linux")]
fn install_baseos_payload(temp: &Path, dest: &Path) -> std::io::Result<()> {
    let f = std::fs::File::open(temp)?;
    f.sync_all()?;
    drop(f);
    std::fs::rename(temp, dest)?;
    if let Some(dir) = dest.parent() {
        if let Ok(d) = std::fs::File::open(dir) {
            let _ = d.sync_all();
        }
    }
    Ok(())
}

#[cfg(target_os = "linux")]
fn curl_text(url: &str) -> Result<String, String> {
    let out = std::process::Command::new("curl")
        .args(["-fsSL", "--connect-timeout", "10", "--max-time", "30", url])
        .output()
        .map_err(|_| "CURL IS MISSING".to_string())?;
    if !out.status.success() {
        return Err("GITHUB UNREACHABLE".into());
    }
    Ok(String::from_utf8_lossy(&out.stdout).into_owned())
}

#[cfg(target_os = "linux")]
fn content_length(url: &str) -> Option<u64> {
    let out = std::process::Command::new("curl")
        .args(["-fsSLI", "--connect-timeout", "10", "--max-time", "30", url])
        .output()
        .ok()?;
    let text = String::from_utf8_lossy(&out.stdout);
    text.lines().rev().find_map(|line| {
        let (k, v) = line.split_once(':')?;
        if k.eq_ignore_ascii_case("content-length") {
            v.trim().parse().ok()
        } else {
            None
        }
    })
}

#[cfg(target_os = "linux")]
fn download(
    url: &str,
    path: &Path,
    total: u64,
    tx: &Sender<Msg>,
    label: &str,
    from: f32,
    to: f32,
) -> Result<(), String> {
    let mut child = std::process::Command::new("curl")
        .args([
            "-fsSL",
            "--connect-timeout",
            "15",
            "--max-time",
            "600",
            "-o",
        ])
        .arg(path)
        .arg(url)
        .spawn()
        .map_err(|_| "CURL IS MISSING".to_string())?;
    loop {
        if let Ok(Some(status)) = child.try_wait() {
            if !status.success() {
                return Err("DOWNLOAD FAILED".into());
            }
            break;
        }
        if total > 0 {
            let got = std::fs::metadata(path).map(|m| m.len()).unwrap_or(0);
            let p = (got as f32 / total as f32).clamp(0.0, 1.0);
            send(
                tx,
                Phase::Downloading,
                &format!("{label}  {} / {}", mib(got), mib(total)),
                from + p * (to - from),
            );
        }
        std::thread::sleep(Duration::from_millis(150));
    }
    let got = std::fs::metadata(path).map(|m| m.len()).unwrap_or(0);
    let detail = if total > 0 {
        format!("{label}  {} / {}", mib(got), mib(total))
    } else {
        format!("{label}  {}", mib(got))
    };
    send(tx, Phase::Downloading, &detail, to);
    Ok(())
}

#[cfg(target_os = "linux")]
fn mib(bytes: u64) -> String {
    format!("{:.1} MB", bytes as f32 / (1024.0 * 1024.0))
}

#[cfg(target_os = "linux")]
fn verify_checksum(path: &Path, name: &str, sums: &str) -> Result<(), String> {
    let expected = sums
        .lines()
        .find_map(|line| {
            let mut parts = line.split_whitespace();
            let hash = parts.next()?;
            let file = parts.next()?.trim_start_matches('*');
            (file == name).then_some(hash)
        })
        .ok_or_else(|| "CHECKSUM MISSING".to_string())?;
    let out = std::process::Command::new("sha256sum")
        .arg(path)
        .output()
        .map_err(|_| "SHA256SUM IS MISSING".to_string())?;
    let actual = String::from_utf8_lossy(&out.stdout);
    let actual = actual
        .split_whitespace()
        .next()
        .ok_or_else(|| "CHECKSUM FAILED".to_string())?;
    if actual.eq_ignore_ascii_case(expected) {
        Ok(())
    } else {
        Err("CHECKSUM MISMATCH".into())
    }
}

#[cfg(target_os = "linux")]
fn staged_version(stage: &Path) -> Result<(), String> {
    let frontend = stage.join("System/frontend");
    let out = std::process::Command::new("/lib/ld-linux-aarch64.so.1")
        .arg(&frontend)
        .arg("--version")
        .output()
        .map_err(|_| "STAGED FRONTEND WILL NOT START".to_string())?;
    if out.status.success() {
        Ok(())
    } else {
        Err("STAGED FRONTEND WILL NOT START".into())
    }
}

#[cfg(target_os = "linux")]
fn install(stage: &Path, tx: &Sender<Msg>, from: f32, to: f32) -> Result<(), String> {
    // System files and the shipped template only: Config, Games, Saves, BIOS,
    // Screenshots and Logs stay exactly as the user left them.
    let mut files = Vec::new();
    for root in ["System", "Overlays"] {
        walk(&stage.join(root), &mut files);
    }
    let template = stage.join("Themes/_template.ini");
    let frontend = stage.join("System/frontend");
    files.retain(|p| p != &frontend);
    files.sort();
    if template.is_file() {
        files.push(template);
    }
    files.push(frontend);

    let total = files.len().max(1);
    for (i, file) in files.iter().enumerate() {
        let rel = file.strip_prefix(stage).map_err(|_| "BAD PAYLOAD PATH")?;
        let dest = Path::new(".").join(rel);
        if let Some(parent) = dest.parent() {
            std::fs::create_dir_all(parent).map_err(|e| format!("MKDIR: {e}"))?;
        }
        let bytes = std::fs::read(file).map_err(|e| format!("READ: {e}"))?;
        crate::util::write_file_atomic(&dest, &bytes).map_err(|e| format!("WRITE: {e}"))?;
        let p = from + (i + 1) as f32 / total as f32 * (to - from);
        send(tx, Phase::Installing, &format!("{} / {}", i + 1, total), p);
    }
    Ok(())
}

#[cfg(target_os = "linux")]
fn walk(path: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(path) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            walk(&path, out);
        } else if path.is_file() {
            out.push(path);
        }
    }
}

#[cfg(any(target_os = "linux", test))]
fn is_newer(latest: &str, current: &str) -> bool {
    match (version(latest), version(current)) {
        (Some(a), Some(b)) => a > b,
        _ => latest.trim_start_matches('v') != current.trim_start_matches('v'),
    }
}

#[cfg(any(target_os = "linux", test))]
fn version(s: &str) -> Option<(u32, u32, u32)> {
    let mut p = s.trim().trim_start_matches('v').split('.');
    Some((
        p.next()?.parse().ok()?,
        p.next()?.parse().ok()?,
        p.next()?.split('-').next()?.parse().ok()?,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn version_order_is_numeric() {
        assert!(is_newer("1.10.0", "1.9.9"));
        assert!(is_newer("2.0.0", "1.99.99"));
        assert!(!is_newer("1.1.0", "1.1.0"));
        assert!(!is_newer("1.0.9", "1.1.0"));
        assert_eq!(
            baseos_asset_name("rg35xxsp", "1.7.2"),
            "baseos-rg35xxsp-1.7.2.bosupd"
        );
        assert_eq!(
            release_tag("https://github.com/pvaibhav/BaseOS/releases/tag/v1.7.2").as_deref(),
            Some("v1.7.2")
        );
    }
}
