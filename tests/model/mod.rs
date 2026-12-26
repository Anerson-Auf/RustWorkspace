#![allow(non_snake_case)]

use crate::{native::hwnd, protocol::*};
use ::windows::Win32::{Foundation::*, UI::WindowsAndMessaging::*};
pub use ::windows::core;
use std::{cell::RefCell, collections::BTreeMap};

pub const SHELL: usize = 100;
const PID: u32 = 77;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Window {
    pub pid: u32,
    pub style: u32,
    pub extended: u32,
    pub placement: WINDOWPLACEMENT,
    pub visible: bool,
    pub parent: Option<HWND>,
    pub claim: HANDLE,
    pub popups: bool,
}

#[derive(Default)]
pub struct Desktop {
    pub tick: u32,
    pub windows: BTreeMap<usize, Window>,
    pub dpi: u32,
    pub minimized: bool,
    pub ctrl: bool,
    pub escape: bool,
    pub held: bool,
    pub classic: bool,
    pub different_dpi: bool,
    pub reject_embed: bool,
    pub focused: Option<HWND>,
    pub cursor: POINT,
    pub timer: Option<usize>,
    pub settle_timer: Option<usize>,
    pub queue: std::collections::VecDeque<MSG>,
}

thread_local! {
    static DESKTOP: RefCell<Desktop> = RefCell::default();
}

pub fn desktop<T>(f: impl FnOnce(&mut Desktop) -> T) -> T {
    DESKTOP.with_borrow_mut(f)
}

pub fn window<T>(id: usize, f: impl FnOnce(&mut Window) -> T) -> T {
    desktop(|d| f(d.windows.get_mut(&id).expect("unknown model window")))
}

pub fn visible(id: usize) -> bool {
    let (shown, parent) = window(id, |w| (w.visible, w.parent));
    shown && parent.is_none_or(|p| visible(p.0 as _))
}

pub fn title(h: HWND) -> String {
    format!("App {}", h.0 as usize)
}

pub fn candidate(h: HWND, _: HWND) -> Option<Item> {
    let id = h.0 as usize;
    window(id, |w| {
        (w.claim.is_invalid() && w.visible).then(|| Item {
            id,
            pid: w.pid,
            title: title(h),
            app: "fixture".into(),
            mode: Mode::Auto,
        })
    })
}

pub fn list(shell: HWND) -> Vec<Item> {
    (1..=3)
        .filter_map(|id| candidate(hwnd(id), shell))
        .collect()
}

pub fn setup() -> BTreeMap<usize, Window> {
    let windows: BTreeMap<_, _> = (1..=3)
        .map(|id| {
            let show = [SW_SHOWNORMAL, SW_SHOWMAXIMIZED, SW_SHOWMINIMIZED][id - 1];
            let style = [0, WS_MAXIMIZE.0, WS_MINIMIZE.0][id - 1];
            (
                id,
                Window {
                    pid: PID,
                    style: (WS_OVERLAPPEDWINDOW | WS_VISIBLE).0 | style,
                    extended: (WS_EX_APPWINDOW | WS_EX_CLIENTEDGE).0,
                    placement: WINDOWPLACEMENT {
                        length: size_of::<WINDOWPLACEMENT>() as _,
                        showCmd: show.0 as _,
                        rcNormalPosition: RECT {
                            left: id as i32 * 15,
                            top: 31,
                            right: 410,
                            bottom: 550,
                        },
                        ..Default::default()
                    },
                    visible: true,
                    popups: true,
                    ..Default::default()
                },
            )
        })
        .collect();
    desktop(|d| {
        *d = Desktop {
            windows: windows.clone(),
            dpi: 96,
            ..Default::default()
        }
    });
    windows
}

pub mod Win32 {
    pub use ::windows::Win32::System;
    pub mod Foundation {
        pub use ::windows::Win32::Foundation::*;
        pub fn SetLastError(_: WIN32_ERROR) {}
        pub fn GetLastError() -> WIN32_ERROR {
            ERROR_SUCCESS
        }
    }
    pub mod Graphics {
        pub use ::windows::Win32::Graphics::Dwm;
        pub mod Gdi {
            use super::super::Foundation::*;
            pub use ::windows::Win32::Graphics::Gdi::{
                RDW_ALLCHILDREN, RDW_FRAME, RDW_INVALIDATE, RedrawWindow,
            };
            pub fn ClientToScreen(_: HWND, _: &mut POINT) -> ::windows::core::BOOL {
                true.into()
            }
        }
    }
    pub mod UI {
        pub mod Accessibility {
            pub use ::windows::Win32::UI::Accessibility::HWINEVENTHOOK;
            pub fn SetWinEventHook(
                _: u32,
                _: u32,
                _: Option<()>,
                _: ::windows::Win32::UI::Accessibility::WINEVENTPROC,
                _: u32,
                _: u32,
                _: u32,
            ) -> HWINEVENTHOOK {
                HWINEVENTHOOK(1 as _)
            }
            pub fn UnhookWinEvent(_: HWINEVENTHOOK) {}
        }
        pub mod Input {
            pub mod KeyboardAndMouse {
                use super::super::super::Foundation::*;
                use crate::model::desktop;
                pub use ::windows::Win32::UI::Input::KeyboardAndMouse::{
                    HOT_KEY_MODIFIERS, MOD_ALT, MOD_CONTROL, MOD_NOREPEAT, VIRTUAL_KEY, VK_CONTROL,
                    VK_DOWN, VK_ESCAPE, VK_LBUTTON, VK_M, VK_NEXT, VK_O, VK_OEM_MINUS, VK_OEM_PLUS,
                    VK_PRIOR, VK_RIGHT,
                };
                pub fn GetAsyncKeyState(key: i32) -> i16 {
                    if desktop(|d| {
                        (key == VK_CONTROL.0 as i32 && d.ctrl)
                            || (key == VK_ESCAPE.0 as i32 && d.escape)
                            || (key == VK_LBUTTON.0 as i32 && d.held)
                    }) {
                        -1
                    } else {
                        0
                    }
                }
                pub fn IsWindowEnabled(_: HWND) -> ::windows::core::BOOL {
                    true.into()
                }
                pub fn SetFocus(_: Option<HWND>) {}
                pub fn RegisterHotKey(_: Option<HWND>, _: i32, _: HOT_KEY_MODIFIERS, _: u32) {
                    panic!("unexpected hotkey")
                }
                pub fn UnregisterHotKey(_: Option<HWND>, _: i32) {
                    panic!("unexpected hotkey")
                }
            }
        }
        pub mod HiDpi {
            use crate::model::*;
            pub use ::windows::Win32::UI::HiDpi::{
                DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetThreadDpiAwarenessContext,
            };
            pub fn GetDpiForWindow(_: HWND) -> u32 {
                desktop(|d| d.dpi)
            }
            pub fn GetWindowDpiAwarenessContext(_: HWND) -> bool {
                desktop(|d| !d.different_dpi)
            }
            pub fn GetThreadDpiAwarenessContext() -> bool {
                true
            }
            pub fn AreDpiAwarenessContextsEqual(a: bool, b: bool) -> core::BOOL {
                (a == b).into()
            }
        }
        pub mod Shell {
            use crate::model::*;
            pub fn DefSubclassProc(_: HWND, _: u32, _: WPARAM, _: LPARAM) -> LRESULT {
                unreachable!()
            }
            pub fn SetWindowSubclass(
                _: HWND,
                _: ::windows::Win32::UI::Shell::SUBCLASSPROC,
                _: usize,
                _: usize,
            ) -> core::BOOL {
                true.into()
            }
        }
        pub mod WindowsAndMessaging {
            use super::super::Foundation::*;
            use crate::model::{SHELL, Window, core, desktop, hwnd, visible, window};
            pub use ::windows::Win32::UI::WindowsAndMessaging::{
                EVENT_OBJECT_DESTROY, EVENT_OBJECT_LOCATIONCHANGE, EVENT_OBJECT_NAMECHANGE,
                EVENT_OBJECT_SHOW, EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_MINIMIZEEND,
                EVENT_SYSTEM_MINIMIZESTART, EVENT_SYSTEM_MOVESIZEEND, EnumWindows, GET_WINDOW_CMD,
                GW_HWNDNEXT, GW_HWNDPREV, GW_OWNER, GWL_EXSTYLE, GWL_STYLE, GetShellWindow,
                GetWindowTextW, HWND_TOP, ICON_BIG, ICON_SMALL, IMAGE_ICON, LR_SHARED, LoadImageW,
                MSG, PM_NOREMOVE, PeekMessageW, SET_WINDOW_POS_FLAGS, SHOW_WINDOW_CMD, SW_HIDE,
                SW_SHOWNOACTIVATE, SW_SHOWNORMAL, SWP_ASYNCWINDOWPOS, SWP_FRAMECHANGED,
                SWP_NOACTIVATE, SWP_NOCOPYBITS, SWP_NOMOVE, SWP_NOOWNERZORDER, SWP_NOSIZE,
                SWP_NOZORDER, SWP_SHOWWINDOW, SendMessageW, WINDOW_EX_STYLE, WINDOW_LONG_PTR_INDEX,
                WINDOW_STYLE, WINDOWPLACEMENT, WINEVENT_OUTOFCONTEXT, WM_APP, WM_CLOSE, WM_HOTKEY,
                WM_QUIT, WM_SETICON, WM_TIMER, WS_CAPTION, WS_CHILD, WS_CLIPCHILDREN,
                WS_EX_APPWINDOW, WS_EX_CLIENTEDGE, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW,
                WS_EX_TOPMOST, WS_EX_WINDOWEDGE, WS_MAXIMIZE, WS_MINIMIZE, WS_POPUP, WS_THICKFRAME,
                WS_VISIBLE,
            };
            use core::{BOOL, PCWSTR};
            pub fn GetForegroundWindow() -> HWND {
                HWND::default()
            }
            pub fn GetMessageTime() -> i32 {
                desktop(|d| d.tick as i32)
            }
            pub fn GetWindow(_: HWND, _: GET_WINDOW_CMD) -> Result<HWND, ()> {
                unreachable!()
            }
            pub fn TranslateMessage(_: &MSG) {
                unreachable!()
            }
            pub fn DispatchMessageW(_: &MSG) {
                unreachable!()
            }
            pub fn PostMessageW(_: Option<HWND>, _: u32, _: WPARAM, _: LPARAM) {
                unreachable!()
            }
            pub fn PostThreadMessageW(_: u32, _: u32, _: WPARAM, _: LPARAM) {
                unreachable!()
            }
            pub fn GetMessageW(msg: &mut MSG, _: Option<HWND>, _: u32, _: u32) -> BOOL {
                *msg = desktop(|d| d.queue.pop_front().expect("unexpected message read"));
                (msg.message != WM_QUIT).into()
            }
            pub fn SetForegroundWindow(h: HWND) {
                desktop(|d| d.focused = Some(h))
            }
            pub fn IsIconic(_: HWND) -> BOOL {
                desktop(|d| d.minimized).into()
            }
            pub fn IsZoomed(h: HWND) -> BOOL {
                window(h.0 as _, |w| w.style & WS_MAXIMIZE.0 != 0).into()
            }
            pub fn IsHungAppWindow(_: HWND) -> BOOL {
                false.into()
            }
            pub fn GetCursorPos(p: &mut POINT) -> Result<(), ()> {
                *p = desktop(|d| d.cursor);
                Ok(())
            }
            pub fn GetWindowRect(_: HWND, r: &mut RECT) -> Result<(), ()> {
                *r = RECT {
                    left: 0,
                    top: 0,
                    right: 800,
                    bottom: 600,
                };
                Ok(())
            }
            pub use GetWindowRect as GetClientRect;
            pub fn SetTimer(_: Option<HWND>, _: usize, delay: u32, _: Option<()>) -> usize {
                if delay != 32 {
                    desktop(|d| assert!(d.settle_timer.replace(18).is_none()));
                    return 18;
                }
                desktop(|d| {
                    assert!(d.timer.is_none());
                    d.timer = Some(17)
                });
                17
            }
            pub fn KillTimer(_: Option<HWND>, timer: usize) {
                assert_eq!(
                    desktop(|d| if timer == 18 {
                        d.settle_timer.take()
                    } else {
                        d.timer.take()
                    }),
                    Some(timer)
                )
            }
            pub fn GetWindowThreadProcessId(h: HWND, pid: Option<&mut u32>) {
                *pid.unwrap() = window(h.0 as _, |w| w.pid);
            }
            pub fn GetClassNameW(_: HWND, buf: &mut [u16]) -> i32 {
                let class = if desktop(|d| d.classic) {
                    "Notepad"
                } else {
                    "Fixture"
                };
                for (dest, ch) in buf.iter_mut().zip(class.encode_utf16()) {
                    *dest = ch;
                }
                class.len() as i32
            }
            pub fn GetWindowPlacement(h: HWND, p: &mut WINDOWPLACEMENT) -> Result<(), ()> {
                *p = window(h.0 as _, |w| w.placement);
                Ok(())
            }
            pub fn SetWindowPlacement(h: HWND, p: &WINDOWPLACEMENT) -> Result<(), ()> {
                window(h.0 as _, |w| {
                    w.placement = *p;
                    w.visible = true;
                    w.style |= WS_VISIBLE.0;
                });
                Ok(())
            }
            pub fn GetWindowLongPtrW(h: HWND, k: WINDOW_LONG_PTR_INDEX) -> isize {
                window(
                    h.0 as _,
                    |w| if k == GWL_STYLE { w.style } else { w.extended },
                ) as isize
            }
            pub fn SetWindowLongPtrW(h: HWND, k: WINDOW_LONG_PTR_INDEX, v: isize) -> isize {
                let prev = GetWindowLongPtrW(h, k);
                window(h.0 as _, |w| {
                    if k == GWL_STYLE {
                        w.style = v as u32
                    } else {
                        w.extended = v as u32
                    }
                });
                prev
            }
            pub fn GetPropW(h: HWND, _: PCWSTR) -> HANDLE {
                window(h.0 as _, |w| w.claim)
            }
            pub fn SetPropW(h: HWND, _: PCWSTR, v: Option<HANDLE>) -> Result<(), ()> {
                window(h.0 as _, |w| w.claim = v.unwrap());
                Ok(())
            }
            pub fn RemovePropW(h: HWND, _: PCWSTR) {
                window(h.0 as _, |w| w.claim = HANDLE::default())
            }
            pub fn IsWindowVisible(h: HWND) -> BOOL {
                (h == hwnd(SHELL) || visible(h.0 as _)).into()
            }
            pub fn ShowWindow(h: HWND, cmd: SHOW_WINDOW_CMD) {
                window(h.0 as _, |w| {
                    w.visible = cmd != SW_HIDE;
                    w.placement.showCmd = cmd.0 as _;
                    if w.visible {
                        w.style |= WS_VISIBLE.0;
                    } else {
                        w.style &= !WS_VISIBLE.0;
                    }
                })
            }
            pub use ShowWindow as ShowWindowAsync;
            pub fn ShowOwnedPopups(h: HWND, visible: bool) {
                window(h.0 as _, |w| w.popups = visible)
            }
            pub fn GetParent(h: HWND) -> Result<HWND, ()> {
                window(h.0 as _, |w| w.parent.ok_or(()))
            }
            pub fn SetParent(h: HWND, parent: Option<HWND>) -> Result<(), ()> {
                if parent.is_some() && desktop(|d| d.reject_embed) {
                    return Err(());
                }
                window(h.0 as _, |w| w.parent = parent);
                Ok(())
            }
            pub fn SetWindowPos(
                h: HWND,
                _: Option<HWND>,
                x: i32,
                y: i32,
                width: i32,
                height: i32,
                flags: SET_WINDOW_POS_FLAGS,
            ) -> Result<(), ()> {
                window(h.0 as _, |w| {
                    if flags.contains(SWP_SHOWWINDOW) {
                        w.visible = true;
                        w.style |= WS_VISIBLE.0;
                        w.placement.showCmd = SW_SHOWNORMAL.0 as _;
                    }
                    if !flags.contains(SWP_NOMOVE) {
                        w.placement.rcNormalPosition = RECT {
                            left: x,
                            top: y,
                            right: x + width,
                            bottom: y + height,
                        };
                    }
                });
                Ok(())
            }
            #[expect(clippy::too_many_arguments, reason = "matches the Win32 signature")]
            pub fn CreateWindowExW(
                _: WINDOW_EX_STYLE,
                _: PCWSTR,
                _: PCWSTR,
                _: WINDOW_STYLE,
                _: i32,
                _: i32,
                _: i32,
                _: i32,
                _: Option<HWND>,
                _: Option<()>,
                _: Option<()>,
                _: Option<()>,
            ) -> Result<HWND, ()> {
                desktop(|d| {
                    let id = d.windows.keys().next_back().copied().unwrap().max(SHELL) + 1;
                    d.windows.insert(id, Window::default());
                    Ok(hwnd(id))
                })
            }
            pub fn DestroyWindow(h: HWND) {
                desktop(|d| {
                    d.windows.remove(&(h.0 as usize)).unwrap();
                })
            }
        }
    }
}
