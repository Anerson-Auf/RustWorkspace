use crate::{native::*, protocol::*};
use std::io::{BufRead, Write};
use windows::Win32::{
    Foundation::*,
    System::Threading::GetCurrentThreadId,
    UI::{Accessibility::*, HiDpi::*, Input::KeyboardAndMouse::*, WindowsAndMessaging::*},
};

const EVENT: u32 = WM_APP + 1;
const INPUT: u32 = WM_APP + 2;
const KEYS: [(i32, VIRTUAL_KEY); 3] = [(1, VK_NEXT), (2, VK_PRIOR), (3, VK_O)];

unsafe extern "system" fn on_event(
    _: HWINEVENTHOOK,
    event: u32,
    h: HWND,
    obj: i32,
    child: i32,
    _: u32,
    _: u32,
) {
    if obj == 0 && child == 0 && !h.is_invalid() {
        unsafe {
            let _ = PostThreadMessageW(
                GetCurrentThreadId(),
                EVENT,
                WPARAM(event as _),
                LPARAM(h.0 as _),
            );
        }
    }
}

struct Hook(HWINEVENTHOOK);
impl Hook {
    fn new(event: u32, process: u32) -> Self {
        Self(unsafe {
            SetWinEventHook(
                event,
                event,
                None,
                Some(on_event),
                process,
                0,
                WINEVENT_OUTOFCONTEXT,
            )
        })
    }
}
impl Drop for Hook {
    fn drop(&mut self) {
        unsafe {
            let _ = UnhookWinEvent(self.0);
        }
    }
}

struct Tab {
    guest: Guest,
    _hooks: [Hook; 3],
}

struct Host {
    shell: HWND,
    tabs: Vec<Tab>,
    active: Option<usize>,
    picker: Option<Vec<Item>>,
    settings: bool,
    keys: bool,
    drag: Option<(usize, usize)>,
}

impl Host {
    fn send(&self, error: Option<&str>) {
        let view = View {
            tabs: self.tabs.iter().map(|t| t.guest.item.clone()).collect(),
            active: self.active,
            picker: self.picker.clone(),
            settings: self.settings,
            error: error.map(str::to_owned),
        };
        if let Ok(line) = serde_json::to_string(&view) {
            let _ = writeln!(std::io::stdout().lock(), "{line}");
        }
    }

    fn index(&self, id: usize) -> Option<usize> {
        self.tabs.iter().position(|t| t.guest.item.id == id)
    }

    fn current(&self) -> Option<&Guest> {
        self.active
            .and_then(|id| self.index(id))
            .map(|i| &self.tabs[i].guest)
    }

    fn sync(&self, raise: bool, focus: bool) {
        let Some(active) = self.current() else { return };
        if let Some(bounds) = area(self.shell).filter(|_| !self.settings && self.picker.is_none()) {
            active.position(bounds, raise);
            if focus {
                active.focus();
            }
        } else {
            active.hide();
        }
    }

    fn select(&mut self, id: usize) {
        if let Some(previous) = self.current()
            && previous.item.id != id
        {
            previous.hide();
        }
        self.active = Some(id);
        self.settings = false;
        self.picker = None;
        self.sync(true, true);
    }

    fn remove(&mut self, i: usize) {
        let selected = self.active == Some(self.tabs[i].guest.item.id);
        self.tabs.remove(i);
        if selected {
            self.active = self
                .tabs
                .get(i.min(self.tabs.len().saturating_sub(1)))
                .map(|t| t.guest.item.id);
            self.sync(true, false);
        }
    }

    fn command(&mut self, cmd: Request) -> Result<(), &'static str> {
        match cmd {
            Request::Pick | Request::Settings => {
                self.settings = matches!(cmd, Request::Settings);
                self.picker = (!self.settings).then(|| list(self.shell));
                self.sync(false, false);
                unsafe {
                    let _ = SetForegroundWindow(self.shell);
                }
            }
            Request::Cancel => {
                self.settings = false;
                self.picker = None;
                self.sync(true, true);
            }
            Request::Attach(id, process, mode) => {
                let item = candidate(hwnd(id), self.shell)
                    .filter(|v| v.pid == process)
                    .ok_or("Window unavailable. Refresh the list.")?;
                let guest = Guest::attach(self.shell, item.clone(), mode).or_else(|e| {
                    if mode == Mode::Auto {
                        Guest::attach(self.shell, item, Mode::Managed)
                    } else {
                        Err(e)
                    }
                })?;
                let hooks = [
                    EVENT_OBJECT_DESTROY,
                    EVENT_OBJECT_NAMECHANGE,
                    EVENT_OBJECT_SHOW,
                ]
                .map(|event| Hook::new(event, process));
                if hooks[0].0.is_invalid() {
                    return Err("Could not monitor this window.");
                }
                self.tabs.push(Tab {
                    guest,
                    _hooks: hooks,
                });
                self.select(id);
            }
            Request::Detach(id) => {
                if let Some(i) = self.index(id) {
                    self.remove(i);
                }
            }
            Request::Select(id) => {
                if self.index(id).is_some() {
                    self.select(id);
                }
            }
            Request::Drag(id) => {
                if self.drag.is_none() && self.index(id).is_some() {
                    let timer = unsafe { SetTimer(None, 0, 32, None) };
                    if timer != 0 {
                        self.drag = Some((timer, id));
                    }
                }
                return Ok(());
            }
            Request::Move(id, target) => {
                if let (Some(i), Some(j)) = (self.index(id), self.index(target)) {
                    let tab = self.tabs.remove(i);
                    self.tabs.insert(j, tab);
                }
            }
            Request::Step(dir) => {
                if let Some(index) = self.active.and_then(|id| self.index(id)) {
                    let next = (index as i32 + dir.signum()).rem_euclid(self.tabs.len() as i32);
                    self.select(self.tabs[next as usize].guest.item.id);
                }
            }
            Request::Exit => {}
        }
        self.foreground();
        Ok(())
    }

    fn drag_end(&mut self, timer: usize) -> Option<Request> {
        let (token, id) = self.drag?;
        if timer != token {
            return None;
        }
        unsafe {
            let cancel = GetAsyncKeyState(VK_ESCAPE.0 as _) < 0;
            if !cancel && GetAsyncKeyState(VK_LBUTTON.0 as _) < 0 {
                return None;
            }
            let _ = KillTimer(None, token);
            self.drag = None;
            let mut p = POINT::default();
            let mut bounds = RECT::default();
            if !cancel
                && GetCursorPos(&mut p).is_ok()
                && GetWindowRect(self.shell, &mut bounds).is_ok()
                && (p.x < bounds.left
                    || p.x >= bounds.right
                    || p.y < bounds.top
                    || p.y >= bounds.bottom)
            {
                return Some(Request::Detach(id));
            }
        }
        None
    }

    fn foreground(&mut self) {
        unsafe {
            let front = GetForegroundWindow();
            let guest = self
                .current()
                .filter(|_| !self.settings && self.picker.is_none())
                .map(|g| g.surface);
            let inside = front == self.shell || guest == Some(front);
            if inside != self.keys {
                self.keys = inside;
                for (id, key) in KEYS {
                    if inside {
                        let _ = RegisterHotKey(
                            None,
                            id,
                            MOD_CONTROL | MOD_ALT | MOD_NOREPEAT,
                            key.0 as u32,
                        );
                    } else {
                        let _ = UnregisterHotKey(None, id);
                    }
                }
            }
            if front == self.shell
                && let Some(g) = guest
                && !IsIconic(self.shell).as_bool()
                && GetWindow(self.shell, GW_HWNDPREV).ok() != Some(g)
            {
                self.sync(true, false);
            } else if guest == Some(front) && GetWindow(front, GW_HWNDNEXT).ok() != Some(self.shell)
            {
                let _ = SetWindowPos(
                    self.shell,
                    Some(front),
                    0,
                    0,
                    0,
                    0,
                    SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE | SWP_ASYNCWINDOWPOS,
                );
            }
        }
    }

    fn event(&mut self, event: u32, h: HWND) {
        if event == EVENT_SYSTEM_FOREGROUND {
            self.foreground();
            return;
        }
        if h == self.shell {
            match event {
                EVENT_SYSTEM_MINIMIZESTART => {
                    if let Some(g) = self.current() {
                        g.hide();
                    }
                }
                EVENT_SYSTEM_MINIMIZEEND | EVENT_OBJECT_LOCATIONCHANGE => {
                    self.sync(event == EVENT_SYSTEM_MINIMIZEEND, false)
                }
                _ => {}
            }
            return;
        }
        if event == EVENT_SYSTEM_MOVESIZEEND {
            unsafe {
                let mut p = POINT::default();
                if GetAsyncKeyState(VK_CONTROL.0 as _) < 0
                    && GetCursorPos(&mut p).is_ok()
                    && let Some(rect) = area(self.shell)
                    && p.x >= rect.left
                    && p.x < rect.right
                    && p.y < rect.top
                    && p.y >= rect.top - BAR * GetDpiForWindow(self.shell) as i32 / 96
                    && let Some(item) = candidate(h, self.shell)
                {
                    let result = self.command(Request::Attach(item.id, item.pid, Mode::Auto));
                    self.send(result.err());
                }
            }
            return;
        }
        let Some(i) = self.index(h.0 as _) else {
            return;
        };
        let guest = &mut self.tabs[i].guest;
        if event == EVENT_OBJECT_DESTROY || !guest.valid() {
            guest.item.pid = 0;
            self.remove(i);
            self.send(None);
        } else if event == EVENT_OBJECT_NAMECHANGE {
            let text = title(h);
            if !text.is_empty() && guest.item.title != text {
                guest.item.title = text;
                if self.picker.is_none() {
                    self.send(None);
                }
            }
        } else if event == EVENT_OBJECT_SHOW
            && (self.settings || self.picker.is_some() || self.active != Some(guest.item.id))
        {
            guest.hide();
        }
    }
}

pub fn run(shell: HWND) {
    unsafe {
        let _ = SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let mut msg = MSG::default();
        let _ = PeekMessageW(&mut msg, None, 0, 0, PM_NOREMOVE);
        let thread = GetCurrentThreadId();
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            for line in std::io::stdin().lock().lines().map_while(Result::ok) {
                if let Ok(cmd) = serde_json::from_str::<Request>(&line) {
                    if tx.send(cmd).is_err() {
                        return;
                    }
                    let _ = PostThreadMessageW(thread, INPUT, WPARAM(0), LPARAM(0));
                }
            }
            let _ = PostThreadMessageW(thread, WM_QUIT, WPARAM(0), LPARAM(0));
        });
        let owner = pid(shell);
        if owner == 0 {
            return;
        }
        let _hooks = [
            Hook::new(EVENT_SYSTEM_FOREGROUND, 0),
            Hook::new(EVENT_SYSTEM_MOVESIZEEND, 0),
            Hook::new(EVENT_OBJECT_LOCATIONCHANGE, owner),
            Hook::new(EVENT_SYSTEM_MINIMIZESTART, owner),
            Hook::new(EVENT_SYSTEM_MINIMIZEEND, owner),
            Hook::new(EVENT_OBJECT_DESTROY, owner),
        ];
        let mut host = Host {
            shell,
            tabs: Vec::new(),
            active: None,
            picker: None,
            settings: false,
            keys: false,
            drag: None,
        };
        host.foreground();
        host.send(None);
        while GetMessageW(&mut msg, None, 0, 0).0 > 0 {
            if !msg.hwnd.is_invalid() {
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
                continue;
            }
            let cmd = match msg.message {
                INPUT => rx.try_recv().ok(),
                WM_TIMER => host.drag_end(msg.wParam.0),
                WM_HOTKEY => match msg.wParam.0 {
                    1 => Some(Request::Step(1)),
                    2 => Some(Request::Step(-1)),
                    3 => Some(Request::Pick),
                    _ => None,
                },
                EVENT => {
                    let h = hwnd(msg.lParam.0 as _);
                    let event = msg.wParam.0 as u32;
                    if h == shell && event == EVENT_OBJECT_DESTROY {
                        break;
                    }
                    host.event(event, h);
                    None
                }
                _ => None,
            };
            if let Some(cmd) = cmd {
                if matches!(cmd, Request::Exit) {
                    break;
                }
                let result = host.command(cmd);
                host.send(result.err());
            }
        }
    }
}
