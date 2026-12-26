use std::{
    io::{BufRead, BufReader, Write},
    process::{Child, Command, Stdio},
    sync::mpsc,
    thread,
    time::Duration,
};
use windows::{
    Win32::{
        Foundation::*,
        UI::{HiDpi::*, WindowsAndMessaging::*},
    },
    core::{HSTRING, w},
};
#[path = "../src/protocol.rs"]
#[allow(dead_code)]
mod protocol;
use protocol::*;

fn window(name: &str) -> usize {
    let (tx, rx) = mpsc::channel();
    let name = HSTRING::from(name);
    thread::spawn(move || unsafe {
        let _ = SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let h = CreateWindowExW(
            WINDOW_EX_STYLE(0),
            w!("STATIC"),
            &name,
            WS_OVERLAPPEDWINDOW,
            50,
            50,
            400,
            240,
            None,
            None,
            None,
            None,
        )
        .unwrap();
        let _ = ShowWindow(h, SW_SHOWNOACTIVATE);
        tx.send(h.0 as usize).unwrap();
        let mut msg = MSG::default();
        while IsWindow(Some(h)).as_bool() && GetMessageW(&mut msg, None, 0, 0).0 > 0 {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    });
    rx.recv_timeout(Duration::from_secs(3)).unwrap()
}

#[test]
#[ignore = "Win32 guest process for the hosting test"]
fn fixture() {
    let Some(prefix) = std::env::var_os("RW_FIXTURE") else {
        return;
    };
    let prefix = prefix.to_string_lossy();
    let _a = window(&format!("{prefix} alpha"));
    let _b = window(&format!("{prefix} beta"));
    let _ = std::io::stdin().read_line(&mut String::new());
}

#[track_caller]
fn wait_for(mut condition: impl FnMut() -> bool) {
    for _ in 0..100 {
        if condition() {
            return;
        }
        thread::sleep(Duration::from_millis(25));
    }
    assert!(condition(), "Win32 state did not converge");
}

struct Manager {
    child: Child,
    views: mpsc::Receiver<View>,
}
impl Manager {
    fn start(shell: usize) -> Self {
        let mut child = Command::new(env!("CARGO_BIN_EXE_rustworkspace"))
            .args(["--host", &shell.to_string()])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let out = child.stdout.take().unwrap();
        let (tx, views) = mpsc::channel();
        thread::spawn(move || {
            for line in BufReader::new(out).lines().map_while(Result::ok) {
                let _ = tx.send(serde_json::from_str(&line).unwrap());
            }
        });
        let manager = Self { child, views };
        assert!(manager.recv().tabs.is_empty());
        manager
    }
    #[track_caller]
    fn recv(&self) -> View {
        let view = self.views.recv_timeout(Duration::from_secs(5)).unwrap();
        assert!(view.error.is_none(), "{:?}", view.error);
        view
    }
    #[track_caller]
    fn send(&mut self, cmd: Request) -> View {
        writeln!(
            self.child.stdin.as_mut().unwrap(),
            "{}",
            serde_json::to_string(&cmd).unwrap()
        )
        .unwrap();
        self.recv()
    }
}
impl Drop for Manager {
    fn drop(&mut self) {
        drop(self.child.stdin.take());
        for _ in 0..100 {
            if self.child.try_wait().unwrap().is_some() {
                return;
            }
            thread::sleep(Duration::from_millis(20));
        }
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

#[test]
#[ignore = "creates temporary native windows, needs an interactive Windows desktop"]
fn native_round_trip() {
    let prefix = format!("RW test {}", std::process::id());
    let mut guest = Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "fixture", "--ignored"])
        .env("RW_FIXTURE", &prefix)
        .stdin(Stdio::piped())
        .spawn()
        .unwrap();
    let pid = guest.id();
    let shell = window("Host fixture");
    let mut manager = Manager::start(shell);
    unsafe {
        let _ = SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let find = |s: &str| FindWindowW(None, &HSTRING::from(format!("{prefix} {s}")));
        wait_for(|| find("beta").is_ok());
        let a = find("alpha").unwrap();
        let b = find("beta").unwrap();
        let id = a.0 as usize;
        let other = b.0 as usize;
        let visible = |h| IsWindowVisible(h).as_bool();
        let rect = |h| {
            let mut r = RECT::default();
            GetWindowRect(h, &mut r).unwrap();
            r
        };
        let snapshot = |h| {
            (
                GetWindowLongPtrW(h, GWL_STYLE),
                GetWindowLongPtrW(h, GWL_EXSTYLE),
                rect(h),
            )
        };
        let initial = [snapshot(a), snapshot(b)];
        let rows = manager.send(Request::Pick).picker.unwrap();
        assert!(rows.iter().any(|item| item.id == id));
        let managed = manager.send(Request::Attach(id, pid, Mode::Auto));
        assert_eq!(managed.tabs[0].mode, Mode::Managed);
        wait_for(|| visible(a) && rect(a) != initial[0].2);
        assert!(manager.send(Request::Settings).settings);
        wait_for(|| !visible(a));
        assert!(!manager.send(Request::Cancel).settings);
        wait_for(|| visible(a));
        assert!(GetParent(a).is_err());
        assert_ne!(snapshot(a).1 as u32 & WS_EX_TOOLWINDOW.0, 0);
        let embedded = manager.send(Request::Attach(other, pid, Mode::Embedded));
        assert_eq!(embedded.tabs[1].mode, Mode::Embedded);
        wait_for(|| !visible(a) && visible(b) && GetParent(b).is_ok());
        assert_eq!(manager.send(Request::Step(1)).active, Some(id));
        wait_for(|| visible(a) && !visible(b));
        let before = rect(a);
        let host = HWND(shell as _);
        SetWindowPos(
            host,
            None,
            240,
            200,
            600,
            390,
            SWP_NOACTIVATE | SWP_NOZORDER,
        )
        .unwrap();
        wait_for(|| rect(a).left == before.left + 190 && rect(a).right == before.right + 390);
        let _ = ShowWindowAsync(host, SW_MINIMIZE);
        wait_for(|| !visible(a));
        let _ = ShowWindowAsync(host, SW_RESTORE);
        wait_for(|| visible(a));
        assert_eq!(manager.send(Request::Move(other, id)).tabs[0].id, other);
        assert_eq!(manager.send(Request::Detach(other)).tabs.len(), 1);
        wait_for(|| snapshot(b) == initial[1] && GetParent(b).is_err());
        manager.send(Request::Attach(other, pid, Mode::Embedded));
        drop(manager);
        wait_for(|| [snapshot(a), snapshot(b)] == initial);
        let mut manager = Manager::start(shell);
        manager.send(Request::Attach(id, pid, Mode::Managed));
        PostMessageW(Some(a), WM_CLOSE, WPARAM(0), LPARAM(0)).unwrap();
        assert!(manager.recv().tabs.is_empty());
        manager.send(Request::Attach(other, pid, Mode::Managed));
        PostMessageW(Some(host), WM_CLOSE, WPARAM(0), LPARAM(0)).unwrap();
        wait_for(|| manager.child.try_wait().unwrap().is_some());
        assert_eq!(snapshot(b), initial[1]);
    }
    drop(guest.stdin.take());
    guest.wait().unwrap();
}

#[test]
#[ignore = "interactive GPUI preview with only synthetic window titles"]
fn preview() {
    let profile = std::env::temp_dir().join(format!("rw-preview-{}", std::process::id()));
    std::fs::create_dir(&profile).unwrap();
    window("План на неделю — заметки");
    window(&"Терминал · Длинный заголовок ".repeat(12));
    let mut child = Command::new(env!("CARGO_BIN_EXE_rustworkspace"))
        .env("RUSTWORKSPACE_NO_UPDATE", "1")
        .env("LOCALAPPDATA", &profile)
        .env("RUSTWORKSPACE_PICKER_PID", std::process::id().to_string())
        .args(std::env::var("RW_PREVIEW_SIZE").ok())
        .spawn()
        .unwrap();
    for _ in 0..1100 {
        if child.try_wait().unwrap().is_some() {
            let _ = std::fs::remove_dir_all(&profile);
            return;
        }
        thread::sleep(Duration::from_millis(100));
    }
    let _ = child.kill();
    let _ = child.wait();
    let _ = std::fs::remove_dir_all(profile);
}
