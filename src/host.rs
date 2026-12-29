use crate::protocol::layout::*;
use crate::{native::*, protocol::*};
use std::io::{self, BufRead, Write};
use std::sync::mpsc;
use std::{cell::Cell, rc::Rc};
use windows::Win32::{
    Foundation::*,
    System::Threading::GetCurrentThreadId,
    UI::{Accessibility::*, HiDpi::*, Input::KeyboardAndMouse::*, WindowsAndMessaging::*},
};

const EVENT: u32 = WM_APP + 1;
const INPUT: u32 = WM_APP + 2;
const DESTROY: u32 = WM_APP + 3;
const KEYS: [(i32, VIRTUAL_KEY); 8] = [
    (1, VK_NEXT),
    (2, VK_PRIOR),
    (3, VK_O),
    (4, VK_RIGHT),
    (5, VK_DOWN),
    (6, VK_M),
    (7, VK_OEM_PLUS),
    (8, VK_OEM_MINUS),
];

unsafe extern "system" fn on_event(
    _: HWINEVENTHOOK,
    event: u32,
    h: HWND,
    obj: i32,
    child: i32,
    _: u32,
    time: u32,
) {
    if obj == 0 && child == 0 && !h.is_invalid() {
        let (message, value) = if event == EVENT_OBJECT_DESTROY {
            (DESTROY, time)
        } else {
            (EVENT, event)
        };
        unsafe {
            let _ = PostThreadMessageW(
                GetCurrentThreadId(),
                message,
                WPARAM(value as _),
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
    attached_at: u32,
    hooks: Rc<[Hook; 3]>,
    bounds: Cell<Option<RECT>>,
}

struct Host {
    shell: HWND,
    tabs: Vec<Tab>,
    layout: Layout,
    splitting: Option<Axis>,
    picker: Option<Vec<Item>>,
    settings: bool,
    shortcuts: bool,
    keys: (bool, bool),
    drag: Option<(usize, usize)>,
    settling: Cell<Option<(usize, u8)>>,
}

impl Host {
    fn new(shell: HWND, shortcuts: bool) -> Self {
        Self {
            shell,
            tabs: Vec::new(),
            layout: Layout::default(),
            splitting: None,
            picker: None,
            settings: false,
            shortcuts,
            keys: (false, false),
            drag: None,
            settling: Cell::new(None),
        }
    }

    fn send(&self, output: &mut impl Write, error: Option<&str>) -> io::Result<()> {
        let view = View {
            tabs: self.tabs.iter().map(|t| t.guest.item.clone()).collect(),
            layout: self.layout.clone(),
            splitting: self.splitting,
            picker: self.picker.clone(),
            settings: self.settings,
            error: error.map(str::to_owned),
        };
        let line = serde_json::to_string(&view)?;
        writeln!(output, "{line}")
    }

    fn index(&self, id: usize) -> Option<usize> {
        self.tabs.iter().position(|t| t.guest.item.id == id)
    }

    fn hide_all(&self) {
        for t in &self.tabs {
            if t.bounds.take().is_some() {
                t.guest.hide();
            }
        }
    }

    fn sync(&self, raise: bool, focus: bool) {
        if self.tabs.is_empty() {
            return;
        }
        let Some(rect) = area(self.shell)
            .filter(|_| !self.settings && self.picker.is_none() && self.drag.is_none())
        else {
            self.hide_all();
            return;
        };
        let scale = unsafe { GetDpiForWindow(self.shell) }.max(1) as f32 / 96.;
        let geo = self.layout.geometry(Frame::new(
            (rect.right - rect.left) as f32 / scale,
            (rect.bottom - rect.top) as f32 / scale,
        ));
        let strip = if self.layout.divided() { STRIP } else { 0. };
        let pos = |n: f32| (n * scale).round() as i32;
        // Activate the destination before hiding the outgoing window. Hiding
        // the foreground HWND first lets Windows activate an unrelated app.
        let mut outgoing = Vec::new();
        for t in &self.tabs {
            let target = geo
                .panes
                .iter()
                .find(|(p, _)| p.selected == Some(t.guest.item.id));
            let Some((_, f)) = target.filter(|(_, f)| f.h > strip && f.w >= 1.) else {
                if t.bounds.take().is_some() {
                    outgoing.push(&t.guest);
                }
                continue;
            };
            let r = RECT {
                left: rect.left + pos(f.x),
                top: rect.top + pos(f.y + strip),
                right: rect.left + pos(f.x + f.w),
                bottom: rect.top + pos(f.y + f.h),
            };
            let old = t.bounds.replace(Some(r));
            if raise || old != Some(r) {
                t.guest.position(r, raise || old.is_none());
            }
        }
        if focus
            && let Some(i) = self.layout.current().and_then(|id| self.index(id))
            && self.tabs[i].bounds.get().is_some()
        {
            self.tabs[i].guest.focus();
        }
        for guest in outgoing {
            guest.hide();
        }
        self.schedule_check(3);
    }

    // SWP_ASYNCWINDOWPOS runs on each app's own input queue. A successful
    // return can precede both the actual show and a later shell activation.
    // Coalesce bursts, then verify the completed stack without an idle poll.
    fn schedule_check(&self, remaining: u8) {
        if let Some((timer, n)) = self.settling.get() {
            self.settling.set(Some((timer, n.max(remaining))));
        } else if remaining > 0 {
            let delay = match remaining {
                3 => 40,
                2 => 80,
                _ => 160,
            };
            let timer = unsafe { SetTimer(None, 0, delay, None) };
            if timer != 0 {
                self.settling.set(Some((timer, remaining)));
            }
        }
    }

    fn settle(&self, timer: usize) -> bool {
        let Some((id, remaining)) = self.settling.get() else {
            return false;
        };
        if timer != id {
            return false;
        }
        unsafe {
            let _ = KillTimer(None, id);
        }
        self.settling.set(None);
        if self.settings
            || self.picker.is_some()
            || self.drag.is_some()
            || area(self.shell).is_none()
        {
            return true;
        }
        let mut panes = Vec::new();
        for t in &self.tabs {
            if let Some(r) = t.bounds.get()
                && t.guest.valid()
            {
                if t.guest.needs_show() {
                    t.guest.position(r, false);
                }
                panes.push(t.guest.surface);
            }
        }
        if !panes.is_empty() {
            repair_stack(self.shell, &panes);
            self.schedule_check(remaining - 1);
        }
        true
    }

    fn select(&mut self, id: usize) {
        self.layout.select(id);
        self.settings = false;
        self.picker = None;
        self.splitting = None;
        self.sync(true, true);
    }

    fn remove(&mut self, i: usize) {
        let id = self.tabs[i].guest.item.id;
        if self.drag.is_some_and(|(_, source)| source == id) {
            self.stop_drag();
        }
        let target = self.layout.focused;
        self.layout.remove(id);
        if self.picker.is_some() && self.layout.pane(target).is_none_or(|p| p.ids.is_empty()) {
            self.picker = None;
            self.splitting = None;
        }
        self.tabs.remove(i);
    }

    fn discard_closed(&mut self) {
        let previous = self.tabs.len();
        for i in (0..previous).rev() {
            if !self.tabs[i].guest.valid() {
                self.tabs[i].guest.item.pid = 0;
                self.remove(i);
            }
        }
        if self.tabs.len() != previous {
            self.sync(false, false);
        }
    }

    fn command(&mut self, cmd: Request) -> Result<(), &'static str> {
        // A tab command may arrive before the out-of-context destroy event.
        if matches!(
            cmd,
            Request::Attach(..)
                | Request::Choose(..)
                | Request::PickIn(_)
                | Request::Detach(_)
                | Request::Select(_)
                | Request::Step(_)
                | Request::StepIn(..)
                | Request::Dock(..)
                | Request::Split(_)
        ) {
            self.discard_closed();
        }
        match cmd {
            Request::Split(axis) => {
                let pane = self.layout.pane(self.layout.focused).unwrap();
                if pane.ids.len() > 1 {
                    self.layout
                        .dock(pane.selected.unwrap(), pane.id, DropAt::Edge(axis, false));
                    self.sync(true, true);
                } else if pane.selected.is_some() {
                    self.splitting = Some(axis);
                    return self.command(Request::Pick);
                }
            }
            Request::Pick | Request::PickIn(_) | Request::Settings => {
                if let Request::PickIn(pane) = cmd {
                    if self.layout.pane(pane).is_none() {
                        return Ok(());
                    }
                    self.layout.focused = pane;
                    self.splitting = None;
                }
                if matches!(cmd, Request::Settings) {
                    self.splitting = None;
                }
                self.settings = matches!(cmd, Request::Settings);
                self.picker = (!self.settings).then(|| list(self.shell));
                self.sync(false, false);
                unsafe {
                    let _ = SetForegroundWindow(self.shell);
                }
            }
            Request::Cancel => {
                self.splitting = None;
                self.settings = false;
                self.picker = None;
                self.sync(true, true);
            }
            Request::Choose(_, id, process, mode) | Request::Attach(id, process, mode) => {
                // A click can be queued while the destination pane is closing.
                if let Request::Choose(target, ..) = cmd
                    && (self.picker.is_none() || self.layout.focused != target)
                {
                    return Ok(());
                }
                let attached_at = unsafe { GetMessageTime() as u32 };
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
                let hooks = self
                    .tabs
                    .iter()
                    .find(|t| t.guest.item.pid == process)
                    .map(|t| t.hooks.clone())
                    .unwrap_or_else(|| {
                        Rc::new(
                            [
                                EVENT_OBJECT_DESTROY,
                                EVENT_OBJECT_NAMECHANGE,
                                EVENT_OBJECT_SHOW,
                            ]
                            .map(|event| Hook::new(event, process)),
                        )
                    });
                if hooks[0].0.is_invalid() {
                    return Err("Could not monitor this window.");
                }
                self.tabs.push(Tab {
                    guest,
                    attached_at,
                    hooks,
                    bounds: Cell::new(None),
                });
                self.layout.insert(id);
                if let Some(axis) = self.splitting.take() {
                    self.layout
                        .dock(id, self.layout.focused, DropAt::Edge(axis, false));
                }
                self.select(id);
            }
            Request::Detach(id) => {
                if let Some(i) = self.index(id) {
                    self.remove(i);
                    self.sync(false, false);
                }
            }
            Request::Select(id) => {
                if self.index(id).is_some() {
                    self.select(id);
                }
            }
            Request::Drag(id) => {
                if self.shortcuts && self.index(id).is_some() {
                    let timer = self
                        .drag
                        .map(|(timer, _)| timer)
                        .unwrap_or_else(|| unsafe { SetTimer(None, 0, 32, None) });
                    if timer != 0 {
                        self.drag = Some((timer, id));
                        self.hide_all();
                    }
                }
                return Ok(());
            }
            Request::CancelDrag => {
                self.stop_drag();
                self.sync(true, false);
            }
            Request::Dock(id, pane, at) => {
                self.stop_drag();
                self.layout.dock(id, pane, at);
                self.sync(true, true);
            }
            Request::Merge(pane) => {
                self.layout.merge(pane);
                self.sync(true, true);
            }
            Request::Flatten => {
                self.layout.flatten();
                self.sync(true, true);
            }
            Request::Nudge(grow) => {
                if let Some(r) = area(self.shell) {
                    let scale = unsafe { GetDpiForWindow(self.shell) }.max(1) as f32 / 96.;
                    self.layout.nudge(
                        Frame::new(
                            (r.right - r.left) as f32 / scale,
                            (r.bottom - r.top) as f32 / scale,
                        ),
                        grow,
                    );
                    self.sync(false, false);
                }
            }
            Request::Resize(id, ratio, _) => {
                self.layout.resize(id, ratio);
                self.sync(false, false);
                return Ok(());
            }
            Request::Step(dir) | Request::StepIn(_, dir) => {
                if let Request::StepIn(id, _) = cmd {
                    if self.layout.pane(id).is_none() {
                        return Ok(());
                    }
                    self.layout.focused = id;
                }
                if let Some(id) = self.layout.next_tab(dir) {
                    self.select(id);
                }
            }
            Request::Exit => {}
        }
        self.foreground(false);
        Ok(())
    }

    fn stop_drag(&mut self) {
        if let Some((token, _)) = self.drag.take() {
            unsafe {
                let _ = KillTimer(None, token);
            }
        }
    }

    fn drag_end(&mut self, timer: usize, output: &mut impl Write) -> io::Result<Option<Request>> {
        let Some((token, id)) = self.drag else {
            return Ok(None);
        };
        if timer != token {
            return Ok(None);
        }
        unsafe {
            let cancel = GetAsyncKeyState(VK_ESCAPE.0 as _) < 0;
            if !cancel && GetAsyncKeyState(VK_LBUTTON.0 as _) < 0 {
                return Ok(None);
            }
            self.stop_drag();
            let mut p = POINT::default();
            let mut bounds = RECT::default();
            if !cancel
                && self.index(id).is_some()
                && GetCursorPos(&mut p).is_ok()
                && GetWindowRect(self.shell, &mut bounds).is_ok()
                && (p.x < bounds.left
                    || p.x >= bounds.right
                    || p.y < bounds.top
                    || p.y >= bounds.bottom)
            {
                return Ok(Some(Request::Detach(id)));
            }
        }
        self.sync(true, false);
        self.send(output, None)?;
        Ok(None)
    }

    fn foreground(&mut self, track_focus: bool) {
        unsafe {
            let front = GetForegroundWindow();
            let guest = self
                .tabs
                .iter()
                .find(|t| t.bounds.get().is_some() && t.guest.surface == front && t.guest.valid());
            let inside = self.shortcuts && (front == self.shell || guest.is_some());
            let keys = (
                inside,
                inside && self.layout.divided() && self.picker.is_none() && !self.settings,
            );
            if keys != self.keys {
                let previous = std::mem::replace(&mut self.keys, keys);
                for (id, key) in KEYS {
                    let (enabled, was) = if id >= 6 {
                        (keys.1, previous.1)
                    } else {
                        (keys.0, previous.0)
                    };
                    if enabled == was {
                        continue;
                    }
                    if enabled {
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
            if inside && self.tabs.iter().any(|t| t.bounds.get().is_some()) {
                self.schedule_check(3);
            }
            if front == self.shell
                && self.tabs.iter().any(|t| t.bounds.get().is_some())
                && GetWindow(front, GW_HWNDPREV)
                    .ok()
                    .is_none_or(|h| !self.tabs.iter().any(|t| t.guest.surface == h))
            {
                self.sync(true, false);
            } else if let Some(tab) = guest {
                let mut above = front;
                for h in self
                    .tabs
                    .iter()
                    .filter(|t| {
                        t.bounds.get().is_some() && t.guest.surface != front && t.guest.valid()
                    })
                    .map(|t| t.guest.surface)
                    .chain([self.shell])
                {
                    if GetWindow(above, GW_HWNDNEXT).ok() != Some(h) {
                        let _ = SetWindowPos(
                            h,
                            Some(above),
                            0,
                            0,
                            0,
                            0,
                            SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE | SWP_ASYNCWINDOWPOS,
                        );
                    }
                    above = h;
                }
                if track_focus && self.layout.current() != Some(tab.guest.item.id) {
                    self.layout.select(tab.guest.item.id);
                }
            }
        }
    }

    fn destroyed(&mut self, h: HWND, time: u32, output: &mut impl Write) -> io::Result<()> {
        let Some(i) = self.index(h.0 as _) else {
            return Ok(());
        };
        let tab = &mut self.tabs[i];
        // A destroy notification can precede HWND invalidation. Only ignore
        // an older event for a still-owned replacement. Both clocks wrap at 32 bits.
        if (time.wrapping_sub(tab.attached_at) as i32) < 0 && tab.guest.valid() {
            return Ok(());
        }
        tab.guest.item.pid = 0;
        self.discard_closed();
        self.send(output, None)
    }

    fn event(&mut self, event: u32, h: HWND, output: &mut impl Write) -> io::Result<()> {
        if event == EVENT_SYSTEM_FOREGROUND {
            let before = self.layout.current();
            self.foreground(true);
            if self.layout.current() != before {
                self.send(output, None)?;
            }
            return Ok(());
        }
        if h == self.shell {
            match event {
                EVENT_SYSTEM_MINIMIZESTART => {
                    self.hide_all();
                }
                EVENT_SYSTEM_MINIMIZEEND | EVENT_OBJECT_LOCATIONCHANGE => {
                    self.sync(event == EVENT_SYSTEM_MINIMIZEEND, false)
                }
                _ => {}
            }
            return Ok(());
        }
        if self.shortcuts && event == EVENT_SYSTEM_MOVESIZEEND {
            unsafe {
                let mut p = POINT::default();
                if GetAsyncKeyState(VK_CONTROL.0 as _) < 0
                    && GetCursorPos(&mut p).is_ok()
                    && let Some(rect) = area(self.shell)
                    && p.x >= rect.left
                    && p.x < rect.right
                    && p.y < rect.top
                    && p.y >= rect.top - bar_height(GetDpiForWindow(self.shell))
                    && let Some(item) = candidate(h, self.shell)
                {
                    let result = self.command(Request::Attach(item.id, item.pid, Mode::Auto));
                    self.send(output, result.err())?;
                }
            }
            return Ok(());
        }
        let Some(i) = self.index(h.0 as _) else {
            return Ok(());
        };
        let tab = &mut self.tabs[i];
        let guest = &mut tab.guest;
        if !guest.valid() {
            self.discard_closed();
            self.send(output, None)?;
        } else if event == EVENT_OBJECT_NAMECHANGE {
            let text = title(h);
            if !text.is_empty() && guest.item.title != text {
                guest.item.title = text;
                if self.picker.is_none() {
                    self.send(output, None)?;
                }
            }
        } else if event == EVENT_OBJECT_SHOW && tab.bounds.get().is_none() {
            guest.hide();
        }
        Ok(())
    }
}

// Restore only panes that actually fell behind the shell. Placing them
// relative to the shell avoids raising the workspace over other apps.
// Lowering our own shell below the contiguous group also works when Windows
// rejects HWND_TOP for a guest process without foreground privileges.
fn repair_stack(shell: HWND, panes: &[HWND]) {
    unsafe {
        let flags =
            SWP_NOACTIVATE | SWP_NOOWNERZORDER | SWP_NOMOVE | SWP_NOSIZE | SWP_ASYNCWINDOWPOS;
        // In the usual case the visible panes immediately precede the shell.
        let mut cursor = shell;
        let mut found = 0;
        for _ in 0..panes.len() + 8 {
            let Ok(h) = GetWindow(cursor, GW_HWNDPREV) else {
                break;
            };
            cursor = h;
            if panes.contains(&h) {
                found += 1;
                if found == panes.len() {
                    return;
                }
            }
        }
        cursor = shell;
        let mut last = shell;
        let mut contiguous = true;
        let mut behind = Vec::new();
        for _ in 0..512 {
            let Ok(h) = GetWindow(cursor, GW_HWNDNEXT) else {
                break;
            };
            cursor = h;
            if panes.contains(&h) {
                if contiguous {
                    last = h;
                } else {
                    behind.push(h);
                }
                found += 1;
                if found >= panes.len() {
                    break;
                }
            } else if IsWindowVisible(h).as_bool() {
                contiguous = false;
            }
        }
        if last != shell {
            let _ = SetWindowPos(shell, Some(last), 0, 0, 0, 0, flags);
        }
        for h in behind {
            let _ = SetWindowPos(h, Some(shell), 0, 0, 0, 0, flags);
        }
    }
}

fn read_input(input: impl BufRead, tx: mpsc::Sender<Request>, mut notify: impl FnMut(u32)) {
    for line in input.lines().map_while(Result::ok) {
        if let Ok(cmd) = serde_json::from_str::<Request>(&line) {
            if tx.send(cmd).is_err() {
                return;
            }
            notify(INPUT);
        }
    }
    notify(WM_QUIT);
}

pub fn run(shell: HWND, shortcuts: bool) {
    unsafe {
        let _ = SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let mut msg = MSG::default();
        let _ = PeekMessageW(&mut msg, None, 0, 0, PM_NOREMOVE);
        let thread = GetCurrentThreadId();
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            read_input(io::stdin().lock(), tx, |message| {
                let _ = PostThreadMessageW(thread, message, WPARAM(0), LPARAM(0));
            });
        });
        let owner = pid(shell);
        if owner == 0 {
            return;
        }
        let _hooks = [
            Hook::new(EVENT_SYSTEM_FOREGROUND, 0),
            Hook::new(EVENT_OBJECT_LOCATIONCHANGE, owner),
            Hook::new(EVENT_SYSTEM_MINIMIZESTART, owner),
            Hook::new(EVENT_SYSTEM_MINIMIZEEND, owner),
            Hook::new(EVENT_OBJECT_DESTROY, owner),
        ];
        let _drop_hook = shortcuts.then(|| Hook::new(EVENT_SYSTEM_MOVESIZEEND, 0));
        let _ = serve(shell, shortcuts, rx, io::stdout().lock());
    }
}

fn serve(
    shell: HWND,
    shortcuts: bool,
    rx: mpsc::Receiver<Request>,
    mut output: impl Write,
) -> io::Result<()> {
    unsafe {
        let mut msg = MSG::default();
        let mut host = Host::new(shell, shortcuts);
        host.foreground(false);
        host.send(&mut output, None)?;
        while GetMessageW(&mut msg, None, 0, 0).0 > 0 {
            if !msg.hwnd.is_invalid() {
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
                continue;
            }
            let cmd = match msg.message {
                INPUT => rx.try_recv().ok(),
                WM_TIMER if host.settle(msg.wParam.0) => None,
                WM_TIMER => host.drag_end(msg.wParam.0, &mut output)?,
                WM_HOTKEY if shortcuts => match msg.wParam.0 {
                    1 => Some(Request::Step(1)),
                    2 => Some(Request::Step(-1)),
                    3 => Some(Request::Pick),
                    4 if host.picker.is_none() && !host.settings => {
                        Some(Request::Split(Axis::Columns))
                    }
                    5 if host.picker.is_none() && !host.settings => {
                        Some(Request::Split(Axis::Rows))
                    }
                    7 => Some(Request::Nudge(true)),
                    8 => Some(Request::Nudge(false)),
                    6 if host.picker.is_none() && !host.settings => Some(Request::Flatten),
                    _ => None,
                },
                DESTROY => {
                    let h = hwnd(msg.lParam.0 as _);
                    if h == shell {
                        break;
                    }
                    host.destroyed(h, msg.wParam.0 as u32, &mut output)?;
                    None
                }
                EVENT => {
                    host.event(msg.wParam.0 as u32, hwnd(msg.lParam.0 as _), &mut output)?;
                    None
                }
                _ => None,
            };
            if let Some(cmd) = cmd {
                if matches!(cmd, Request::Exit) {
                    break;
                }
                let silent = matches!(cmd, Request::Resize(_, _, false) | Request::Drag(_));
                let result = host.command(cmd);
                if !silent || result.is_err() {
                    host.send(&mut output, result.err())?;
                }
            }
        }
        Ok(())
    }
}
