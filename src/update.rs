use ring::{digest, signature};
use semver::Version;
use serde::Deserialize;
use std::{
    fs,
    io::Read,
    os::windows::{fs::OpenOptionsExt, io::AsRawHandle, process::CommandExt},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
use windows::Win32::{
    Foundation::{HANDLE, WAIT_OBJECT_0, WAIT_TIMEOUT},
    System::Threading::*,
};

#[path = "update/windows.rs"]
mod install;
pub use install::{apply, confirm, running};
const API: &str = "repos/Anerson-Auf/RustWorkspace/releases";
const BIN: &str = "RustWorkspace.exe";
const SIG: &str = "RustWorkspace.exe.sig";
const NEXT: &str = "RustWorkspace.next.exe";
const OLD: &str = "RustWorkspace.previous.exe";
const LIMIT: u64 = 128 * 1024 * 1024;
pub const CURRENT: &str = env!("CARGO_PKG_VERSION");
type Result<T> = std::result::Result<T, &'static str>;

#[derive(Deserialize)]
struct Release {
    tag_name: String,
    assets: Vec<Asset>,
    draft: bool,
    prerelease: bool,
}
#[derive(Deserialize)]
struct Asset {
    name: String,
    id: u64,
    size: u64,
}

pub struct Ready {
    pub version: Version,
    path: PathBuf,
    signature: Vec<u8>,
}

type Progress = async_channel::Sender<u8>;
fn get(endpoint: &str, output: fs::File, limit: u64, progress: Option<&Progress>) -> Result<()> {
    let path = PathBuf::from(std::env::var_os("ProgramFiles").ok_or("Install GitHub CLI.")?)
        .join("GitHub CLI/gh.exe");
    let mut cmd = Command::new(path);
    cmd.args([
        "api",
        "--hostname",
        "github.com",
        &format!("{API}/{endpoint}"),
    ]);
    if endpoint != "latest" {
        cmd.args(["-H", "Accept: application/octet-stream"]);
    }
    let monitor = output.try_clone().map_err(|_| "Could not read the file.")?;
    let mut child = cmd
        .env("GH_NO_UPDATE_NOTIFIER", "1")
        .env("GH_PROMPT_DISABLED", "1")
        .stdin(Stdio::null())
        .stdout(output)
        .stderr(Stdio::null())
        .creation_flags(CREATE_NO_WINDOW.0)
        .spawn()
        .map_err(|_| "Updates require GitHub CLI.")?;
    let start = Instant::now();
    loop {
        let result = unsafe { WaitForSingleObject(HANDLE(child.as_raw_handle()), 200) };
        let bytes = monitor.metadata().map_or(0, |m| m.len());
        if let Some(tx) = progress {
            let _ = tx.try_send((bytes.saturating_mul(100) / limit).min(100) as u8);
        }
        if bytes > limit
            || (result != WAIT_OBJECT_0 && result != WAIT_TIMEOUT)
            || start.elapsed() > Duration::from_secs(if progress.is_some() { 300 } else { 30 })
        {
            let _ = child.kill();
            let _ = child.wait();
            return Err(if bytes > limit {
                "Download interrupted."
            } else {
                "GitHub timed out."
            });
        }
        if result == WAIT_OBJECT_0 {
            break;
        }
    }
    if child.wait().is_ok_and(|s| s.success()) {
        Ok(())
    } else {
        Err("Check your connection and run gh auth login.")
    }
}
fn verify(mut data: impl Read, version: &Version, bytes: &[u8]) -> bool {
    let mut hash = digest::Context::new(&digest::SHA256);
    let mut buf = [0; 65536];
    loop {
        match data.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => hash.update(&buf[..n]),
            Err(_) => return false,
        }
    }
    let mut message = format!("RustWorkspace/v{version}\n").into_bytes();
    message.extend_from_slice(hash.finish().as_ref());
    signature::UnparsedPublicKey::new(
        &signature::RSA_PKCS1_2048_8192_SHA256,
        include_bytes!("../assets/update.der"),
    )
    .verify(&message, bytes)
    .is_ok()
}

fn newer(release: &Release, current: &str) -> Option<Version> {
    let v = Version::parse(release.tag_name.strip_prefix('v')?).ok()?;
    (!release.draft
        && !release.prerelease
        && v.pre.is_empty()
        && v.build.is_empty()
        && v > Version::parse(current).ok()?)
    .then_some(v)
}

fn download(
    release: &Release,
    name: &str,
    dir: &Path,
    max: u64,
    progress: Option<&Progress>,
) -> Result<PathBuf> {
    let asset = release
        .assets
        .iter()
        .find(|a| a.name == name && a.size > 0 && a.size <= max)
        .ok_or("Incomplete release.")?;
    let path = dir.join(name);
    get(
        &format!("assets/{}", asset.id),
        fs::File::create_new(&path).map_err(|_| "Folder access denied.")?,
        asset.size,
        progress,
    )?;
    if fs::metadata(&path).map(|m| m.len()).ok() != Some(asset.size) {
        return Err("Download interrupted.");
    }
    Ok(path)
}

struct Cache(PathBuf);
impl Drop for Cache {
    fn drop(&mut self) {
        for file in [BIN, SIG, "release.json"] {
            let _ = fs::remove_file(self.0.join(file));
        }
        let _ = fs::remove_dir(&self.0);
    }
}

fn later_path() -> Option<PathBuf> {
    Some(
        PathBuf::from(std::env::var_os("LOCALAPPDATA")?)
            .join("RustWorkspace")
            .join("later"),
    )
}
fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}
fn deferred(value: &str, version: &Version, at: u64) -> bool {
    value
        .split_once(' ')
        .is_some_and(|(v, t)| v == version.to_string() && t.parse::<u64>().unwrap_or(0) > at)
}
fn fetch(dir: &Path, current: &str, manual: bool, progress: &Progress) -> Result<Option<Ready>> {
    let cache = dir.join(format!(".rustworkspace-{}", std::process::id()));
    fs::create_dir(&cache).map_err(|_| "Move RustWorkspace to a writable folder.")?;
    let cache = Cache(cache);
    let metadata = cache.0.join("release.json");
    get(
        "latest",
        fs::File::create_new(&metadata).map_err(|_| "Folder access denied.")?,
        2 << 20,
        None,
    )?;
    let release: Release =
        serde_json::from_reader(fs::File::open(metadata).map_err(|_| "Could not read the file.")?)
            .map_err(|_| "Could not read release information.")?;
    let Some(version) = newer(&release, current) else {
        return Ok(None);
    };
    if !manual
        && let Some(later) = later_path().and_then(|path| fs::read_to_string(path).ok())
        && deferred(&later, &version, now())
    {
        return Ok(None);
    }
    let signature = fs::read(download(&release, SIG, &cache.0, 1024, None)?)
        .map_err(|_| "Signature missing.")?;
    let path = dir.join(NEXT);
    if fs::File::open(&path).is_ok_and(|f| verify(f, &version, &signature)) {
        return Ok(Some(Ready {
            version,
            path,
            signature,
        }));
    }
    let binary = download(&release, BIN, &cache.0, LIMIT, Some(progress))?;
    if !verify(
        fs::File::open(&binary).map_err(|_| "Could not read the file.")?,
        &version,
        &signature,
    ) {
        return Err("Invalid update signature.");
    }
    fs::rename(binary, &path).map_err(|_| "Could not stage the update.")?;
    Ok(Some(Ready {
        version,
        path,
        signature,
    }))
}

pub fn check(manual: bool, progress: Progress) -> Result<Option<Ready>> {
    let path = std::env::current_exe().map_err(|_| "App path unavailable.")?;
    if !path.ends_with(BIN) && !path.ends_with("rustworkspace.exe") {
        return Err("Rename the app to RustWorkspace.exe.");
    }
    let dir = path.parent().unwrap();
    let key = dir.join("update-key.der");
    if key.exists()
        && fs::read(key).ok().as_deref() != Some(&include_bytes!("../assets/update.der")[..])
    {
        return Err("Invalid update signature.");
    }
    fetch(dir, CURRENT, manual, &progress)
}

impl Ready {
    pub fn postpone(&self) -> Result<()> {
        let path = later_path().ok_or("Folder access denied.")?;
        fs::create_dir_all(path.parent().unwrap())
            .and_then(|_| fs::write(path, format!("{} {}", self.version, now() + 86400)))
            .map_err(|_| "Folder access denied.")
    }
    pub fn launch(&self) -> Result<()> {
        let file = fs::OpenOptions::new()
            .read(true)
            .share_mode(1)
            .open(&self.path)
            .map_err(|_| "Check for updates again.")?;
        if !verify(&file, &self.version, &self.signature) {
            return Err("Invalid update signature.");
        }
        Command::new(&self.path)
            .args(["--apply", &std::process::id().to_string()])
            .spawn()
            .map_err(|_| "Could not launch the update.")?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_stable_upgrades() {
        for (tag, ok) in [
            ("v1.0.1", true),
            ("v0.9.9", false),
            ("v1.0.0", false),
            ("v2.0.0-alpha", false),
            ("v1.0.1+dev", false),
            ("latest", false),
        ] {
            let release = Release {
                tag_name: tag.into(),
                assets: vec![],
                draft: false,
                prerelease: false,
            };
            assert_eq!(newer(&release, "1.0.0").is_some(), ok);
        }
    }
    #[test]
    fn reminder_expires_and_does_not_hide_later_versions() {
        let v = Version::new(1, 2, 3);
        assert!(deferred("1.2.3 500", &v, 499));
        assert!(!deferred("1.2.3 500", &v, 500));
        assert!(!deferred("1.2.2 500", &v, 499));
    }
    #[test]
    fn reject_invalid_signature() {
        assert!(!verify(&b"MZ"[..], &Version::new(1, 0, 1), &[0; 384]));
    }
    #[test]
    #[ignore = "requires a published release and an authenticated GitHub CLI"]
    fn verify_release() {
        let dir = std::env::temp_dir().join(format!("rw-verify-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        let ready = fetch(&dir, "0.0.0", true, &async_channel::bounded(1).0)
            .unwrap()
            .unwrap();
        assert_eq!(ready.version.to_string(), CURRENT);
        assert!(!verify(
            fs::File::open(&ready.path).unwrap(),
            &Version::new(9, 9, 9),
            &ready.signature
        ));
        fs::remove_file(ready.path).unwrap();
        fs::remove_dir(dir).unwrap();
    }
}
