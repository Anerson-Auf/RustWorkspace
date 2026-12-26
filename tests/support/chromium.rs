use super::*;
use std::path::PathBuf;
use windows::Win32::Graphics::{
    Dwm::*,
    Gdi::{GetWindowRgnBox, NULLREGION},
};

struct Browser {
    profile: PathBuf,
    child: Child,
    hwnd: HWND,
}

fn caption(h: HWND) -> String {
    let mut name = [0u16; 128];
    let len = unsafe { GetWindowTextW(h, &mut name) };
    String::from_utf16_lossy(&name[..len as usize])
}

unsafe extern "system" fn find_app(h: HWND, data: LPARAM) -> windows::core::BOOL {
    unsafe {
        let browser = &mut *(data.0 as *mut Browser);
        let mut pid = 0;
        GetWindowThreadProcessId(h, Some(&mut pid));
        if pid == browser.child.id()
            && IsWindowVisible(h).as_bool()
            && caption(h).starts_with("RW-frame-")
        {
            browser.hwnd = h;
            return false.into();
        }
        true.into()
    }
}

impl Browser {
    fn launch() -> Self {
        let exe = std::env::var_os("RW_TEST_CHROMIUM").expect("Provide a test Chromium executable");
        let profile = std::env::temp_dir().join(format!("rw-browser-{}", std::process::id()));
        std::fs::create_dir(&profile).unwrap();
        let file = profile.join("fixture.html");
        std::fs::write(
            &file,
            r#"<!doctype html><meta charset="utf-8"><title>RW-frame-start</title>
<style>body{background:#297761;color:white;font:28px sans-serif}</style>
<body>RustWorkspace compositor test<script>
let frame=0;

function ready(){
    requestAnimationFrame(()=>requestAnimationFrame(()=>{
        document.title='RW-frame-'+(++frame)+'-'+document.visibilityState;
        document.body.firstChild.textContent=document.title;
        setTimeout(ready,125);
    }));
}
ready();
</script>"#,
        )
        .unwrap();
        let child = Command::new(exe)
            .arg(format!("--user-data-dir={}", profile.display()))
            .args([
                "--no-first-run",
                "--no-default-browser-check",
                "--disable-background-networking",
                "--disable-sync",
                "--disable-extensions",
                "--host-resolver-rules=MAP * ~NOTFOUND",
            ])
            .arg(format!(
                "--app=file:///{}",
                file.display().to_string().replace('\\', "/")
            ))
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        let mut browser = Self {
            profile,
            child,
            hwnd: HWND::default(),
        };
        for _ in 0..150 {
            unsafe {
                let _ = EnumWindows(Some(find_app), LPARAM(&mut browser as *mut Self as isize));
            }
            if !browser.hwnd.is_invalid() {
                return browser;
            }
            thread::sleep(Duration::from_millis(100));
        }
        panic!("Test browser did not render the local fixture")
    }
}
impl Drop for Browser {
    fn drop(&mut self) {
        unsafe {
            let mut pid = 0;
            if !self.hwnd.is_invalid()
                && GetWindowThreadProcessId(self.hwnd, Some(&mut pid)) != 0
                && pid == self.child.id()
            {
                let _ = PostMessageW(Some(self.hwnd), WM_CLOSE, WPARAM(0), LPARAM(0));
            }
        }
        for _ in 0..50 {
            if let Ok(Some(_)) = self.child.try_wait() {
                break;
            }
            thread::sleep(Duration::from_millis(100));
        }
        if self.child.try_wait().is_ok_and(|s| s.is_none()) {
            let _ = self.child.kill();
            let _ = self.child.wait();
        }
        let _ = std::fs::remove_dir_all(&self.profile);
    }
}

pub(super) fn masked(h: HWND) -> bool {
    unsafe {
        let mut cloaked = 0u32;
        let _ = DwmGetWindowAttribute(h, DWMWA_CLOAKED, (&mut cloaked as *mut u32).cast(), 4);
        cloaked & DWM_CLOAKED_APP != 0 || GetWindowRgnBox(h, &mut RECT::default()) == NULLREGION
    }
}

#[test]
#[ignore = "companion window for the interactive compositor test"]
fn peer() {
    if let Ok(prefix) = std::env::var("RW_FIXTURE") {
        window_on(&format!("{prefix} alpha"), None);
        let _ = std::io::stdin().read_line(&mut String::new());
    }
}

#[test]
#[ignore = "uses an isolated Chromium test binary with a temporary local page"]
fn compositor() {
    unsafe {
        let _ = SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let prefix = format!("RW compositor {}", std::process::id());
        let mut peer = Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "chromium::peer", "--ignored"])
            .creation_flags(CREATE_NO_WINDOW.0)
            .env("RW_FIXTURE", &prefix)
            .stdin(Stdio::piped())
            .spawn()
            .unwrap();
        let browser = Browser::launch();
        let second = FindWindowW(None, &HSTRING::from(format!("{prefix} alpha"))).unwrap();
        let h = browser.hwnd;
        let shell = window_on("RW browser host", None);
        let host = HWND(shell as _);
        let resize = |width| {
            SetWindowPos(
                host,
                None,
                0,
                0,
                width,
                560,
                SWP_NOACTIVATE | SWP_NOZORDER | SWP_NOMOVE,
            )
            .unwrap()
        };
        resize(900);
        let mut manager = Manager::spawn(
            Command::new(env!("CARGO_BIN_EXE_rustworkspace")),
            shell,
            browser.child.id(),
        );
        let initial = caption(h);
        manager.post(Request::Attach(h.0 as _, browser.child.id(), Mode::Auto));
        wait_for(|| {
            caption(h) != initial
                && GetWindowLongPtrW(h, GWL_EXSTYLE) as u32 & WS_EX_TOOLWINDOW.0 != 0
        });
        assert_panes_above(host, &[h]);
        manager.post(Request::Attach(second.0 as _, peer.id(), Mode::Managed));
        for n in 0..4 {
            if n > 0 {
                manager.post(Request::Select(second.0 as _));
            }
            wait_for(|| masked(h) || !IsWindowVisible(h).as_bool());
            assert!(
                IsWindowVisible(h).as_bool(),
                "managed Chromium was hidden with SW_HIDE"
            );
            assert!(masked(h));
            manager.post(Request::Select(h.0 as _));
            wait_for(|| !masked(h) && IsWindowVisible(h).as_bool());
            assert_panes_above(host, &[h]);
            next_frame(h);
            if n == 2 {
                resize(960);
            }
        }
        manager.post(Request::Split(Axis::Columns));
        wait_for(|| {
            let (mut a, mut b) = (RECT::default(), RECT::default());
            GetWindowRect(second, &mut a).unwrap();
            GetWindowRect(h, &mut b).unwrap();
            IsWindowVisible(second).as_bool() && a.right < b.left && a.top == b.top
        });
        assert_panes_above(host, &[second, h]);
        next_frame(h);
        manager.post(Request::Settings);
        wait_for(|| masked(h));
        drop(manager);
        drop(peer.stdin.take());
        peer.wait().unwrap();
        wait_for(|| !masked(h) && IsWindowVisible(h).as_bool());
    }
}

fn next_frame(h: HWND) {
    let frame = caption(h);
    wait_for(|| {
        let next = caption(h);
        next != frame && next.ends_with("-visible")
    });
}
