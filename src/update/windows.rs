use super::{BIN, CURRENT, NEXT, OLD};
use std::{
    env, fs, io,
    os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle},
    path::Path,
    process::{self, Command},
    thread,
    time::{Duration, Instant},
};
use windows::{
    Win32::{
        Foundation::{ERROR_INVALID_PARAMETER, HANDLE, WAIT_OBJECT_0},
        System::Threading::*,
    },
    core::{HSTRING, w},
};

const UNINSTALL: &str = r"Software\Microsoft\Windows\CurrentVersion\Uninstall\{126F1E96-7206-4CAF-9BB0-AADD7F11F7C0}_is1";

pub fn running() -> Option<OwnedHandle> {
    unsafe {
        let handle = CreateMutexW(None, false, w!("Local\\RustWorkspace.Running")).ok()?;
        Some(OwnedHandle::from_raw_handle(handle.0))
    }
}

fn wait_exit(pid: u32) -> io::Result<()> {
    unsafe {
        let handle = match OpenProcess(PROCESS_SYNCHRONIZE, false, pid) {
            Ok(handle) => OwnedHandle::from_raw_handle(handle.0),
            Err(error) if error.code() == ERROR_INVALID_PARAMETER.to_hresult() => return Ok(()),
            Err(error) => return Err(io::Error::other(error)),
        };
        if WaitForSingleObject(HANDLE(handle.as_raw_handle()), 60_000) != WAIT_OBJECT_0 {
            return Err(io::Error::other("Previous process still running"));
        }
    }
    Ok(())
}

fn ready_name(pid: u32) -> HSTRING {
    HSTRING::from(format!("Local\\RustWorkspace.Ready.{pid}"))
}

fn start_and_confirm(bin: &Path) -> io::Result<()> {
    let id = process::id();
    let ready = unsafe {
        let handle = CreateEventW(None, true, false, &ready_name(id)).map_err(io::Error::other)?;
        OwnedHandle::from_raw_handle(handle.0)
    };
    let mut child = Command::new(bin)
        .arg("--updated")
        .arg(id.to_string())
        .spawn()?;
    let handles = [HANDLE(ready.as_raw_handle()), HANDLE(child.as_raw_handle())];
    if unsafe { WaitForMultipleObjects(&handles, false, 60_000) } == WAIT_OBJECT_0 {
        return Ok(());
    }
    if child.try_wait()?.is_none() {
        child.kill()?;
        child.wait()?;
    }
    Err(io::Error::other("Updated app did not confirm startup"))
}

fn replace(from: &Path, to: &Path) -> io::Result<()> {
    let start = Instant::now();
    loop {
        match fs::rename(from, to) {
            Err(_) if start.elapsed() < Duration::from_secs(4) => {
                thread::sleep(Duration::from_millis(100))
            }
            result => return result,
        }
    }
}

fn swap(
    bin: &Path,
    candidate: &Path,
    confirm: impl FnOnce(&Path) -> io::Result<()>,
) -> io::Result<()> {
    let backup = bin.with_file_name(OLD);
    fs::hard_link(bin, &backup).or_else(|_| {
        let mut dest = fs::File::create_new(&backup)?;
        io::copy(&mut fs::File::open(bin)?, &mut dest)?;
        dest.sync_all()
    })?;
    if let Err(e) = replace(candidate, bin) {
        let _ = fs::remove_file(backup);
        return Err(e);
    }
    if let Err(e) = confirm(bin) {
        replace(&backup, bin)?;
        return Err(e);
    }
    let _ = fs::remove_file(backup);
    Ok(())
}

pub fn apply(pid: u32) -> io::Result<()> {
    let path = env::current_exe()?;
    if !path.ends_with(NEXT) {
        return Err(io::Error::other("Unexpected updater path"));
    }
    wait_exit(pid)?;
    let bin = path.with_file_name(BIN);
    let temp = path.with_file_name(format!(".rustworkspace-{}.tmp", process::id()));
    let result = (|| {
        let mut output = fs::File::create_new(&temp)?;
        io::copy(&mut fs::File::open(&path)?, &mut output)?;
        output.sync_all()?;
        drop(output);
        swap(&bin, &temp, start_and_confirm)
    })();
    if result.is_err() {
        let _ = fs::remove_file(&temp);
        if !path.with_file_name(OLD).exists() {
            Command::new(bin)
                .arg("--rollback")
                .arg(process::id().to_string())
                .spawn()?;
        }
    }
    result
}

fn refresh_installed_version(bin: &Path) {
    if !bin.with_file_name("update-key.der").is_file() {
        return;
    }
    if let Ok(key) = windows_registry::CURRENT_USER
        .options()
        .read()
        .write()
        .open(UNINSTALL)
        && let Ok(location) = key.get_string("InstallLocation")
        && Some(Path::new(&location)) == bin.parent()
    {
        let _ = key.set_string("DisplayVersion", CURRENT);
        let _ = key.set_string("DisplayName", "RustWorkspace");
    }
}

pub fn confirm() -> Option<&'static str> {
    let mut args = env::args().skip(1);
    let rollback = match args.next()?.as_str() {
        "--rollback" => true,
        "--updated" => false,
        _ => return None,
    };
    let pid = args.next()?.parse::<u32>().ok()?;
    let bin = env::current_exe().ok()?;
    if !rollback {
        unsafe {
            let handle = OpenEventW(EVENT_MODIFY_STATE, false, &ready_name(pid)).ok()?;
            let event = OwnedHandle::from_raw_handle(handle.0);
            SetEvent(HANDLE(event.as_raw_handle())).ok()?;
        }
    }
    refresh_installed_version(&bin);
    thread::spawn(move || {
        if wait_exit(pid).is_ok() {
            let _ = fs::remove_file(bin.with_file_name(NEXT));
        }
    });
    Some(if rollback {
        "Update failed. Previous version restored."
    } else {
        "Update installed."
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn keeps_only_confirmed_builds() -> io::Result<()> {
        let dir = env::temp_dir().join(format!("rw-swap-{}", process::id()));
        fs::create_dir(&dir)?;
        let bin = dir.join(BIN);
        let next = dir.join(NEXT);
        for ok in [false, true] {
            fs::write(&bin, b"previous")?;
            fs::write(&next, b"candidate")?;
            let result = swap(&bin, &next, |path| {
                assert_eq!(fs::read(path)?, b"candidate");
                assert_eq!(fs::read(dir.join(OLD))?, b"previous");
                if ok {
                    Ok(())
                } else {
                    Err(io::Error::other("startup failed"))
                }
            });
            assert_eq!(result.is_ok(), ok);
            assert_eq!(
                fs::read(&bin)?,
                if ok {
                    &b"candidate"[..]
                } else {
                    &b"previous"[..]
                }
            );
            assert!(!dir.join(OLD).exists());
        }
        fs::remove_file(bin)?;
        fs::remove_dir(dir)
    }
}
