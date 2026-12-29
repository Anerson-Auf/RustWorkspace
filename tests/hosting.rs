use std::{
    io::{BufRead, BufReader, Write},
    os::windows::process::CommandExt,
    process::{Child, Command, Stdio},
    sync::mpsc,
    thread,
    time::Duration,
};
use windows::{
    Win32::{
        Foundation::*,
        System::{StationsAndDesktops::*, Threading::CREATE_NO_WINDOW},
        UI::{HiDpi::*, WindowsAndMessaging::*},
    },
    core::{HSTRING, w},
};
#[path = "../src/desktop.rs"]
mod desktop;
#[path = "../src/protocol.rs"]
#[allow(dead_code)]
mod protocol;
use protocol::{layout::*, *};

fn window_on(name: &str, private: Option<&str>) -> usize {
    fixture_window(name, private, false)
}
fn fixture_window(name: &str, private: Option<&str>, qt: bool) -> usize {
    let (tx, rx) = mpsc::channel();
    let name = HSTRING::from(name);
    let private = private.map(str::to_owned);
    thread::spawn(move || unsafe {
        if let Some(desk) = private {
            desktop::enter(&desk).unwrap();
        }
        let _ = SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let class = if qt {
            unsafe extern "system" fn window_proc(
                h: HWND,
                msg: u32,
                wp: WPARAM,
                lp: LPARAM,
            ) -> LRESULT {
                unsafe { DefWindowProcW(h, msg, wp, lp) }
            }
            let spec = WNDCLASSW {
                lpfnWndProc: Some(window_proc),
                hInstance: windows::Win32::System::LibraryLoader::GetModuleHandleW(None)
                    .unwrap()
                    .into(),
                lpszClassName: w!("Qt6QWindowIcon"),
                ..Default::default()
            };
            assert_ne!(RegisterClassW(&spec), 0);
            spec.lpszClassName
        } else {
            w!("STATIC")
        };
        let h = CreateWindowExW(
            WINDOW_EX_STYLE(0),
            class,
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
    let desk = std::env::var(desktop::TEST_DESKTOP).unwrap();
    let _a = window_on(&format!("{prefix} alpha"), Some(&desk));
    fixture_window(&format!("{prefix} qt"), Some(&desk), true);
    let _c = window_on(&format!("{prefix} gamma"), Some(&desk));
    let _b = window_on(&format!("{prefix} beta"), Some(&desk));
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
    fn start(shell: usize, desk: &str, pid: u32) -> Self {
        let mut command = Command::new(env!("CARGO_BIN_EXE_rustworkspace"));
        command.env(desktop::TEST_DESKTOP, desk);
        Self::spawn(command, shell, pid)
    }
    fn spawn(mut command: Command, shell: usize, pid: u32) -> Self {
        let mut child = command
            .args(["--host", &shell.to_string()])
            .env("RUSTWORKSPACE_PICKER_PID", pid.to_string())
            .creation_flags(CREATE_NO_WINDOW.0)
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
    fn post(&mut self, cmd: Request) {
        writeln!(
            self.child.stdin.as_mut().unwrap(),
            "{}",
            serde_json::to_string(&cmd).unwrap()
        )
        .unwrap();
    }
    fn send(&mut self, cmd: Request) -> View {
        self.post(cmd);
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
#[ignore = "creates native windows on a private non-input desktop"]
fn native_round_trip() {
    let desk = format!(
        "{}{}-{}",
        desktop::PREFIX,
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    );
    let handle = unsafe {
        CreateDesktopW(
            &HSTRING::from(&desk),
            windows::core::PCWSTR::null(),
            None,
            DESKTOP_CONTROL_FLAGS(0),
            desktop::ACCESS,
            None,
        )
        .unwrap()
    };
    desktop::enter(&desk).unwrap();
    println!("Verified private non-input desktop {desk}");
    let prefix = format!("RW test {}", std::process::id());
    let mut guest = Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "fixture", "--ignored"])
        .env("RW_FIXTURE", &prefix)
        .env(desktop::TEST_DESKTOP, &desk)
        .creation_flags(CREATE_NO_WINDOW.0)
        .stdin(Stdio::piped())
        .spawn()
        .unwrap();
    let pid = guest.id();
    let shell = window_on("Host fixture", Some(&desk));
    let mut manager = Manager::start(shell, &desk, pid);
    unsafe {
        let _ = SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let find = |s: &str| FindWindowW(None, &HSTRING::from(format!("{prefix} {s}")));
        wait_for(|| find("beta").is_ok());
        let a = find("alpha").unwrap();
        let b = find("beta").unwrap();
        let c = find("gamma").unwrap();
        let third = c.0 as usize;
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
        let initial_c = snapshot(c);
        let rows = manager.send(Request::Pick).picker.unwrap();
        assert_eq!(rows.len(), 4);
        assert!(rows.iter().all(|item| item.pid == pid));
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
        assert_eq!(manager.send(Request::Step(1)).layout.current(), Some(id));
        wait_for(|| visible(a) && !visible(b));
        let before = rect(a);
        let host = HWND(shell as _);
        // Pane minimums are in logical pixels. Keep the requested content size
        // independent of both display scaling and the native window frame.
        let dpi = GetDpiForWindow(host) as i32;
        let px = |n: i32| (n * dpi + 48) / 96;
        let mut client = RECT::default();
        GetClientRect(host, &mut client).unwrap();
        let outer = rect(host);
        let width = px(600) + outer.right - outer.left - client.right;
        let height = px(390) + px(BAR) + outer.bottom - outer.top - client.bottom;
        let left = before.left + 240 - outer.left;
        let top = before.top + 200 - outer.top;
        println!("Testing 600 x 390 logical pixels at {dpi} DPI");
        SetWindowPos(
            host,
            None,
            240,
            200,
            width,
            height,
            SWP_NOACTIVATE | SWP_NOZORDER,
        )
        .unwrap();
        let content = RECT {
            left,
            top,
            right: left + px(600),
            bottom: top + px(390),
        };
        wait_for(|| rect(a) == content);
        let _ = ShowWindowAsync(host, SW_MINIMIZE);
        wait_for(|| !visible(a));
        let _ = ShowWindowAsync(host, SW_RESTORE);
        wait_for(|| visible(a));
        let view = manager.send(Request::Dock(other, 0, DropAt::Tab(id)));
        assert_eq!(view.layout.pane(0).unwrap().ids, [other, id]);
        let mut timings = Vec::new();
        for n in 0..40 {
            let start = std::time::Instant::now();
            let view = manager.send(Request::Step(1));
            let to_a = n % 2 == 1;
            assert_eq!(view.layout.current(), Some(if to_a { id } else { other }));
            while visible(a) != to_a || visible(b) == to_a {
                assert!(start.elapsed() < Duration::from_secs(2));
                thread::yield_now();
            }
            timings.push(start.elapsed());
        }
        timings.sort();
        println!(
            "40 host switches to native visibility: median {:?}, p95 {:?}",
            timings[19], timings[37]
        );
        let view = manager.send(Request::Split(Axis::Columns));
        let geometry = view.layout.geometry(Frame::new(600., 390.));
        assert_eq!(geometry.panes.len(), 2);
        let divider = geometry.bars[0].id;
        wait_for(|| visible(a) && visible(b) && rect(b).right < rect(a).left);
        let surface = GetParent(b).unwrap();
        assert_panes_above(host, &[a, surface]);
        // Simulate one late z-order change after a divider interaction.
        SetWindowPos(
            a,
            Some(host),
            0,
            0,
            0,
            0,
            SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE,
        )
        .unwrap();
        let half = rect(a).left;
        let left_half = rect(b).right;
        manager.send(Request::Resize(divider, 6500, true));
        wait_for(|| {
            rect(a).left > half + 10
                && rect(b).right > left_half + 10
                && rect(b).right < rect(a).left
        });
        assert_panes_above(host, &[a, surface]);
        let wider = rect(a).left;
        let wider_left = rect(b).right;
        manager.send(Request::Nudge(true));
        wait_for(|| rect(a).left < wider && rect(b).right < wider_left);
        let right = rect(a);
        let left = rect(b);
        let picker = manager.send(Request::Split(Axis::Rows));
        assert_eq!(picker.splitting, Some(Axis::Rows));
        let nested = manager.send(Request::Choose(
            picker.layout.focused,
            third,
            pid,
            Mode::Managed,
        ));
        let inner = nested.layout.geometry(Frame::new(600., 390.)).bars[1].id;
        wait_for(|| {
            visible(a)
                && visible(b)
                && visible(c)
                && rect(a).bottom < rect(c).top
                && rect(b) == left
        });
        let old_bottom = rect(a).bottom;
        let old_top = rect(c).top;
        manager.send(Request::Resize(inner, 4000, true));
        wait_for(|| {
            rect(b) == left
                && rect(a).bottom < old_bottom
                && rect(c).top < old_top
                && rect(a).bottom < rect(c).top
                && rect(a).left == right.left
        });
        assert_panes_above(host, &[a, surface, c]);
        let group = nested.layout.owner(id).unwrap().id;
        manager.send(Request::Dock(third, group, DropAt::Center));
        wait_for(|| !visible(a) && visible(c) && visible(b) && rect(c) == right);
        manager.send(Request::StepIn(group, -1));
        wait_for(|| visible(a) && !visible(c) && visible(b));
        manager.send(Request::Detach(third));
        wait_for(|| snapshot(c) == initial_c);
        manager.send(Request::Settings);
        wait_for(|| !visible(a) && !visible(b));
        manager.send(Request::Cancel);
        wait_for(|| visible(a) && visible(b));
        manager.send(Request::Flatten);
        wait_for(|| visible(a) && !visible(b));
        let view = manager.send(Request::Split(Axis::Rows));
        wait_for(|| visible(a) && visible(b) && rect(b).bottom < rect(a).top);
        manager.send(Request::Merge(view.layout.focused));
        wait_for(|| visible(a) && !visible(b));
        assert_eq!(manager.send(Request::Detach(other)).tabs.len(), 1);
        wait_for(|| snapshot(b) == initial[1] && GetParent(b).is_err());
        let picker = manager.send(Request::Split(Axis::Columns));
        assert_eq!(picker.splitting, Some(Axis::Columns));
        assert!(picker.picker.is_some());
        manager.send(Request::Choose(
            picker.layout.focused,
            other,
            pid,
            Mode::Embedded,
        ));
        wait_for(|| visible(a) && visible(b) && rect(a).right < rect(b).left);
        drop(manager);
        wait_for(|| [snapshot(a), snapshot(b)] == initial);
        let placement = |h| {
            let mut p = WINDOWPLACEMENT {
                length: size_of::<WINDOWPLACEMENT>() as _,
                ..Default::default()
            };
            GetWindowPlacement(h, &mut p).unwrap();
            p
        };
        let normal = placement(c);
        for mode in [Mode::Managed, Mode::Embedded] {
            for state in [SW_SHOWMINNOACTIVE, SW_SHOWMAXIMIZED] {
                let _ = ShowWindowAsync(c, state);
                let in_state = || {
                    if state == SW_SHOWMINNOACTIVE {
                        IsIconic(c).as_bool()
                    } else {
                        IsZoomed(c).as_bool()
                    }
                };
                wait_for(in_state);
                let original = placement(c);
                let mut manager = Manager::start(shell, &desk, pid);
                manager.send(Request::Attach(third, pid, mode));
                wait_for(|| {
                    visible(c)
                        && !IsIconic(c).as_bool()
                        && !IsZoomed(c).as_bool()
                        && rect(c) == content
                });
                manager.send(Request::Settings);
                wait_for(|| !visible(c));
                drop(manager);
                wait_for(|| visible(c) && in_state());
                assert_eq!(placement(c).rcNormalPosition, original.rcNormalPosition);
                SetWindowPlacement(c, &normal).unwrap();
                wait_for(|| snapshot(c) == initial_c);
            }
        }
        let mut manager = Manager::start(shell, &desk, pid);
        let qt = find("qt").unwrap();
        for _ in 0..5 {
            check_region(&mut manager, qt, pid);
        }
        manager.send(Request::Attach(id, pid, Mode::Managed));
        PostMessageW(Some(a), WM_CLOSE, WPARAM(0), LPARAM(0)).unwrap();
        assert!(manager.recv().tabs.is_empty());
        manager.send(Request::Attach(other, pid, Mode::Managed));
        PostMessageW(Some(host), WM_CLOSE, WPARAM(0), LPARAM(0)).unwrap();
        wait_for(|| manager.child.try_wait().unwrap().is_some());
        assert_eq!(snapshot(b), initial[1]);
    }
    drop(guest.stdin.take());
    assert!(guest.wait().unwrap().success());
    unsafe { CloseDesktop(handle).unwrap() };
}

#[test]
#[ignore = "interactive GPUI preview with only synthetic window titles"]
fn preview() {
    let profile = std::env::temp_dir().join(format!("rw-preview-{}", std::process::id()));
    std::fs::create_dir(&profile).unwrap();
    let window = |name: &str| window_on(name, None);
    window("Сборка · RustWorkspace");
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
        if let Some(status) = child.try_wait().unwrap() {
            let _ = std::fs::remove_dir_all(&profile);
            assert!(status.success(), "preview exited with {status}");
            return;
        }
        thread::sleep(Duration::from_millis(100));
    }
    let _ = child.kill();
    let _ = child.wait();
    let _ = std::fs::remove_dir_all(profile);
}

#[track_caller]
fn assert_panes_above(shell: HWND, surfaces: &[HWND]) {
    // WS_VISIBLE does not tell us whether the shell itself covers the guest.
    wait_for(|| unsafe {
        let mut h = shell;
        let mut found = 0;
        for _ in 0..512 {
            let Ok(above) = GetWindow(h, GW_HWNDPREV) else {
                break;
            };
            if surfaces.contains(&above) {
                found += 1;
            }
            if found == surfaces.len() {
                return true;
            }
            h = above;
        }
        false
    });
}

#[path = "support/chromium.rs"]
mod chromium;

fn check_region(manager: &mut Manager, qt: HWND, pid: u32) {
    use windows::Win32::Graphics::Gdi::*;
    unsafe {
        let clip = CreateRectRgn(3, 5, 350, 210);
        assert_ne!(SetWindowRgn(qt, Some(clip), true), 0);
        // The other GUI thread may still be applying SetWindowRgn.
        let restored = || {
            let mut r = RECT::default();
            !chromium::masked(qt)
                && GetWindowRgnBox(qt, &mut r) == SIMPLEREGION
                && r == RECT {
                    left: 3,
                    top: 5,
                    right: 350,
                    bottom: 210,
                }
        };
        wait_for(restored);
        let id = qt.0 as usize;
        manager.send(Request::Attach(id, pid, Mode::Auto));
        manager.send(Request::Settings);
        wait_for(|| chromium::masked(qt));
        assert!(IsWindowVisible(qt).as_bool());
        manager.send(Request::Cancel);
        wait_for(restored);
        manager.send(Request::Settings);
        wait_for(|| chromium::masked(qt));
        let view = manager.send(Request::Detach(id));
        assert!(view.tabs.is_empty());
        wait_for(restored);
        manager.send(Request::Cancel);
    }
}
