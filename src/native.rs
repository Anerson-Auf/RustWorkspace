#[path = "native/mask.rs"]
mod mask;
use crate::protocol::{BAR, Item, Mode};
use mask::Mask;
use std::cell::RefCell;
use windows::Win32::Graphics::Gdi::{RDW_ALLCHILDREN, RDW_FRAME, RDW_INVALIDATE, RedrawWindow};
use windows::{
    Win32::{
        Foundation::*,
        Graphics::{Dwm::*, Gdi::ClientToScreen},
        System::{LibraryLoader::GetModuleHandleW, Threading::*},
        UI::{
            HiDpi::*,
            Input::KeyboardAndMouse::IsWindowEnabled,
            Shell::{DefSubclassProc, SetWindowSubclass},
            WindowsAndMessaging::*,
        },
    },
    core::{PCWSTR, PWSTR, w},
};

const CLAIM: PCWSTR = w!("RustWorkspace.host.1");
type Result<T> = std::result::Result<T, &'static str>;

pub fn hwnd(id: usize) -> HWND {
    HWND(id as _)
}

pub fn icon(h: HWND) {
    unsafe {
        let none = 0xfffffffeu32;
        let _ = DwmSetWindowAttribute(h, DWMWA_BORDER_COLOR, (&none as *const u32).cast(), 4);
        let Ok(module) = GetModuleHandleW(None) else {
            return;
        };
        for (kind, size) in [(ICON_BIG, 64), (ICON_SMALL, 16)] {
            if let Ok(image) = LoadImageW(
                Some(module.into()),
                PCWSTR(1 as _),
                IMAGE_ICON,
                size,
                size,
                LR_SHARED,
            ) {
                SendMessageW(
                    h,
                    WM_SETICON,
                    Some(WPARAM(kind as usize)),
                    Some(LPARAM(image.0 as _)),
                );
            }
        }
    }
}

pub fn title(h: HWND) -> String {
    let mut buf = [0; 512];
    let len = unsafe { GetWindowTextW(h, &mut buf) };
    String::from_utf16_lossy(&buf[..len as usize]).replace(['\n', '\r', '\t'], " ")
}

pub fn pid(h: HWND) -> u32 {
    let mut id = 0;
    unsafe {
        GetWindowThreadProcessId(h, Some(&mut id));
    }
    id
}

fn app_name(id: u32) -> Option<String> {
    let mut buf = [0; 1024];
    let mut n = buf.len() as u32;
    unsafe {
        let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, id).ok()?;
        let result =
            QueryFullProcessImageNameW(handle, PROCESS_NAME_WIN32, PWSTR(buf.as_mut_ptr()), &mut n);
        let _ = CloseHandle(handle);
        result.ok()?;
    }
    let path = String::from_utf16_lossy(&buf[..n as usize]);
    Some(
        std::path::Path::new(&path)
            .file_stem()?
            .to_string_lossy()
            .to_string(),
    )
}

pub fn candidate(h: HWND, shell: HWND) -> Option<Item> {
    unsafe {
        let id = pid(h);
        if id == 0
            || id == pid(shell)
            || id == std::process::id()
            || !IsWindowVisible(h).as_bool()
            || GetWindow(h, GW_OWNER).is_ok()
            || !GetPropW(h, CLAIM).is_invalid()
            || GetShellWindow() == h
            || GetWindowLongPtrW(h, GWL_EXSTYLE) as u32
                & (WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TOPMOST).0
                != 0
            || GetWindowLongPtrW(h, GWL_STYLE) as u32 & WS_CHILD.0 != 0
        {
            return None;
        }
        let mut cloaked = 0u32;
        let _ = DwmGetWindowAttribute(h, DWMWA_CLOAKED, (&mut cloaked as *mut u32).cast(), 4);
        let title = title(h);
        if cloaked != 0 || title.trim().is_empty() {
            return None;
        }
        let app = app_name(id)?;
        if [
            "rustworkspace",
            "shellexperiencehost",
            "startmenuexperiencehost",
            "searchhost",
            "textinputhost",
        ]
        .iter()
        .any(|a| app.eq_ignore_ascii_case(a))
        {
            return None;
        }
        Some(Item {
            id: h.0 as _,
            pid: id,
            title,
            app,
            mode: Mode::Auto,
        })
    }
}

pub fn list(shell: HWND) -> Vec<Item> {
    struct Scan {
        shell: HWND,
        items: Vec<Item>,
    }
    unsafe extern "system" fn visit(h: HWND, data: LPARAM) -> windows::core::BOOL {
        let scan = unsafe { &mut *(data.0 as *mut Scan) };
        if let Some(item) = candidate(h, scan.shell) {
            scan.items.push(item);
        }
        true.into()
    }
    let mut scan = Scan {
        shell,
        items: Vec::new(),
    };
    unsafe {
        let _ = EnumWindows(Some(visit), LPARAM((&mut scan as *mut Scan) as _));
    }
    if let Some(filter) = std::env::var("RUSTWORKSPACE_PICKER_PID")
        .ok()
        .and_then(|v| v.parse::<u32>().ok())
    {
        scan.items.retain(|v| v.pid == filter);
    }
    scan.items
}

pub fn bar_height(dpi: u32) -> i32 {
    (BAR * dpi as i32 + 48) / 96
}

pub fn area(shell: HWND) -> Option<RECT> {
    unsafe {
        let mut origin = POINT::default();
        let mut rect = RECT::default();
        if IsIconic(shell).as_bool()
            || !IsWindowVisible(shell).as_bool()
            || !ClientToScreen(shell, &mut origin).as_bool()
        {
            return None;
        }
        GetClientRect(shell, &mut rect).ok()?;
        let inset = bar_height(GetDpiForWindow(shell));
        Some(RECT {
            left: origin.x,
            top: origin.y + inset,
            right: origin.x + rect.right,
            bottom: origin.y + rect.bottom,
        })
    }
}

fn change(h: HWND, index: WINDOW_LONG_PTR_INDEX, value: u32) -> Result<()> {
    unsafe {
        SetLastError(ERROR_SUCCESS);
        if SetWindowLongPtrW(h, index, value as i32 as isize) == 0
            && GetLastError() != ERROR_SUCCESS
        {
            return Err("Windows denied the change. Check app permissions.");
        }
    }
    Ok(())
}

unsafe extern "system" fn surface_proc(
    surface: HWND,
    msg: u32,
    wp: WPARAM,
    lp: LPARAM,
    _: usize,
    guest: usize,
) -> LRESULT {
    unsafe {
        if msg == WM_CLOSE {
            if GetParent(hwnd(guest)).ok() == Some(surface) {
                let _ = PostMessageW(Some(hwnd(guest)), WM_CLOSE, wp, lp);
            }
            return LRESULT(0);
        }
        DefSubclassProc(surface, msg, wp, lp)
    }
}

pub struct Guest {
    pub item: Item,
    style: u32,
    extended: u32,
    placement: WINDOWPLACEMENT,
    pub surface: HWND,
    keep_mapped: bool,
    initial_region: Option<mask::Region>,
    mask: RefCell<Option<Mask>>,
    shell: HWND,
}

impl Guest {
    pub fn attach(shell: HWND, mut item: Item, requested: Mode) -> Result<Self> {
        let h = hwnd(item.id);
        unsafe {
            if IsHungAppWindow(h).as_bool() || !IsWindowEnabled(h).as_bool() {
                return Err("Window busy. Close its dialog and try again.");
            }
            let mut placement = WINDOWPLACEMENT {
                length: size_of::<WINDOWPLACEMENT>() as _,
                ..Default::default()
            };
            GetWindowPlacement(h, &mut placement).map_err(|_| "Window already closed.")?;
            let style = GetWindowLongPtrW(h, GWL_STYLE) as u32;
            let extended = GetWindowLongPtrW(h, GWL_EXSTYLE) as u32;
            let dpi_ok = AreDpiAwarenessContextsEqual(
                GetWindowDpiAwarenessContext(h),
                GetThreadDpiAwarenessContext(),
            )
            .as_bool();
            let mut class = [0; 128];
            let n = GetClassNameW(h, &mut class);
            let class = String::from_utf16_lossy(&class[..n as _]);
            let classic = matches!(class.as_str(), "Notepad" | "WordPadClass" | "MSPaintApp");
            item.mode = match requested {
                Mode::Embedded if !dpi_ok => {
                    return Err("Incompatible DPI settings. Try Managed mode.");
                }
                Mode::Auto if classic && dpi_ok => Mode::Embedded,
                Mode::Embedded => Mode::Embedded,
                _ => Mode::Managed,
            };
            SetPropW(h, CLAIM, Some(HANDLE(shell.0)))
                .map_err(|_| "Access denied. Choose an app with the same privileges.")?;
            let keep_mapped = item.mode == Mode::Managed && mask::compositor_app(&item.app, &class);
            let mut guest = Self {
                keep_mapped,
                initial_region: if keep_mapped {
                    mask::Region::snapshot(h)
                } else {
                    None
                },
                mask: RefCell::new(None),
                item,
                style,
                extended,
                placement,
                surface: h,
                shell,
            };
            // Clearing WS_MINIMIZE in the style alone leaves the window iconic.
            if IsIconic(h).as_bool() || IsZoomed(h).as_bool() {
                let _ = ShowWindow(h, SW_SHOWNOACTIVATE);
            }
            if !keep_mapped {
                let _ = ShowWindow(h, SW_HIDE);
            }
            let borderless =
                style & !(WS_CAPTION | WS_THICKFRAME | WS_MAXIMIZE | WS_MINIMIZE | WS_VISIBLE).0;
            change(
                h,
                GWL_EXSTYLE,
                (extended & !(WS_EX_APPWINDOW | WS_EX_WINDOWEDGE | WS_EX_CLIENTEDGE).0)
                    | WS_EX_TOOLWINDOW.0,
            )?;
            // Rebuilding a themed non-client frame can discard the app's
            // custom window region. Leave shaped managed windows in their
            // original frame and only change their placement and visibility.
            if guest.initial_region.is_some() {
                return Ok(guest);
            }
            if guest.item.mode == Mode::Embedded {
                guest.surface = CreateWindowExW(
                    WS_EX_TOOLWINDOW,
                    w!("STATIC"),
                    w!(""),
                    WS_POPUP | WS_CLIPCHILDREN,
                    0,
                    0,
                    1,
                    1,
                    None,
                    None,
                    None,
                    None,
                )
                .map_err(|_| "Could not create the tab surface.")?;
                if !SetWindowSubclass(guest.surface, Some(surface_proc), 1, guest.item.id).as_bool()
                {
                    return Err("Could not configure the tab surface.");
                }
                change(h, GWL_STYLE, (borderless & !WS_POPUP.0) | WS_CHILD.0)?;
                SetParent(h, Some(guest.surface))
                    .map_err(|_| "Embedding failed. Try Managed mode.")?;
            } else {
                let visible = if keep_mapped { WS_VISIBLE.0 } else { 0 };
                change(h, GWL_STYLE, borderless | WS_POPUP.0 | visible)?;
            }
            SetWindowPos(
                h,
                None,
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED,
            )
            .map_err(|_| "The app rejected the frame change.")?;
            Ok(guest)
        }
    }

    pub fn valid(&self) -> bool {
        let h = hwnd(self.item.id);
        unsafe {
            self.item.pid != 0 && pid(h) == self.item.pid && GetPropW(h, CLAIM).0 == self.shell.0
        }
    }

    pub fn hide(&self) {
        unsafe {
            if self.valid() {
                let _ = ShowOwnedPopups(hwnd(self.item.id), false);
                if self.keep_mapped && !IsHungAppWindow(self.surface).as_bool() {
                    let mut mask = self.mask.borrow_mut();
                    if mask.is_none() {
                        *mask = Mask::apply(self.surface);
                    }
                    if mask.is_some() {
                        return;
                    }
                }
                let _ = ShowWindowAsync(self.surface, SW_HIDE);
            }
        }
    }

    fn reveal(&self) {
        let mut mask = self.mask.borrow_mut();
        if let Some(hidden) = mask.as_mut()
            && hidden.remove(self.surface)
        {
            *mask = None;
        }
    }

    pub fn needs_show(&self) -> bool {
        self.mask.borrow().is_some()
            || unsafe {
                !IsWindowVisible(self.surface).as_bool() || IsIconic(self.surface).as_bool()
            }
    }

    pub fn position(&self, rect: RECT, raise: bool) {
        if !self.valid() {
            return;
        }
        unsafe {
            let h = hwnd(self.item.id);
            let w = (rect.right - rect.left).max(1);
            let height = (rect.bottom - rect.top).max(1);
            let resume = self.keep_mapped && self.needs_show();
            let mut flags = SWP_NOACTIVATE | SWP_ASYNCWINDOWPOS | SWP_SHOWWINDOW;
            if resume {
                if IsIconic(h).as_bool() || !IsWindowVisible(h).as_bool() {
                    let _ = ShowWindowAsync(h, SW_SHOWNOACTIVATE);
                }
                // A compositor can stay suspended after uncovering an unchanged
                // client area. Resize under the mask, then restore the exact
                // layout bounds after releasing it to request a fresh frame.
                if height > 1 && self.mask.borrow().is_some() {
                    let _ = SetWindowPos(
                        h,
                        None,
                        rect.left,
                        rect.top,
                        w,
                        height - 1,
                        SWP_NOACTIVATE | SWP_NOZORDER | SWP_ASYNCWINDOWPOS,
                    );
                }
                self.reveal();
                flags |= SWP_NOCOPYBITS;
            }
            if !raise {
                flags |= SWP_NOZORDER;
            }
            if self.surface != h {
                let _ = SetWindowPos(h, None, 0, 0, w, height, flags | SWP_NOZORDER);
            }
            let _ = SetWindowPos(
                self.surface,
                Some(HWND_TOP),
                rect.left,
                rect.top,
                w,
                height,
                flags,
            );
            if resume {
                let _ = RedrawWindow(
                    Some(h),
                    None,
                    None,
                    RDW_INVALIDATE | RDW_FRAME | RDW_ALLCHILDREN,
                );
            }
            if raise {
                let _ = ShowOwnedPopups(h, true);
            }
        }
    }

    pub fn focus(&self) {
        if !self.valid() {
            return;
        }
        unsafe {
            let h = hwnd(self.item.id);
            let _ = SetForegroundWindow(self.surface);
            if self.surface != h {
                let _ = windows::Win32::UI::Input::KeyboardAndMouse::SetFocus(Some(h));
            }
        }
    }
}

impl Drop for Guest {
    fn drop(&mut self) {
        let h = hwnd(self.item.id);
        unsafe {
            if self.valid() {
                if !self.keep_mapped {
                    let _ = ShowWindow(h, SW_HIDE);
                }
                if self.surface != h && GetParent(h).ok() == Some(self.surface) {
                    let _ = SetParent(h, None);
                }
                let style = if self.keep_mapped {
                    self.style
                } else {
                    self.style & !WS_VISIBLE.0
                };
                let _ = change(h, GWL_EXSTYLE, self.extended);
                if self.initial_region.is_none() {
                    let _ = change(h, GWL_STYLE, style);
                    let _ = SetWindowPos(
                        h,
                        None,
                        0,
                        0,
                        0,
                        0,
                        SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED,
                    );
                }
                let _ = SetWindowPlacement(h, &self.placement);
                if !IsWindowVisible(h).as_bool() {
                    let _ = ShowWindowAsync(h, SW_SHOWNOACTIVATE);
                }
                // Restoring the non-client frame may reset the region.
                // Keep a parked surface masked until its placement is final.
                self.reveal();
                let _ = ShowOwnedPopups(h, true);
                if let Some(region) = self.initial_region.take() {
                    region.restore(h);
                }
                let _ = RemovePropW(h, CLAIM);
            }
            if self.surface != h && GetParent(h).ok() != Some(self.surface) {
                let _ = DestroyWindow(self.surface);
            }
        }
    }
}
