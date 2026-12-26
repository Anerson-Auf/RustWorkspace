//! Keep compositor-backed top-level windows mapped during tab changes.
//! The guest stays responsible for drawing. No surface or frame data is copied.
use windows::Win32::{
    Foundation::HWND,
    Graphics::{Dwm::*, Gdi::*},
};

pub(super) fn compositor_app(app: &str, class: &str) -> bool {
    class.starts_with("Chrome_WidgetWin_")
        || (class.starts_with("Qt") && class.contains("QWindow"))
        || ["Telegram", "Discord", "DiscordPTB", "DiscordCanary"]
            .iter()
            .any(|name| name.eq_ignore_ascii_case(app))
}

fn cloak(h: HWND, hide: bool) -> bool {
    let value = u32::from(hide);
    unsafe {
        DwmSetWindowAttribute(
            h,
            DWMWA_CLOAK,
            (&value as *const u32).cast(),
            size_of_val(&value) as u32,
        )
        .is_ok()
    }
}

pub(super) struct Region(HRGN);
impl Region {
    pub fn snapshot(h: HWND) -> Option<Self> {
        let r = Self::empty()?;
        (unsafe { GetWindowRgn(h, r.0) } != RGN_ERROR).then_some(r)
    }
    pub fn restore(self, h: HWND) {
        unsafe {
            if Self::snapshot(h).is_some_and(|now| EqualRgn(now.0, self.0).as_bool()) {
                return;
            }
            if SetWindowRgn(h, Some(self.0), true) != 0 {
                std::mem::forget(self);
            }
        }
    }
    fn empty() -> Option<Self> {
        let r = unsafe { CreateRectRgn(0, 0, 0, 0) };
        if r.is_invalid() { None } else { Some(Self(r)) }
    }
}
impl Drop for Region {
    fn drop(&mut self) {
        unsafe {
            let _ = DeleteObject(self.0.into());
        }
    }
}

pub(super) enum Mask {
    Cloaked,
    Clipped(Option<Region>),
}

impl Mask {
    pub fn apply(h: HWND) -> Option<Self> {
        if cloak(h, true) {
            return Some(Self::Cloaked);
        }
        // Cross-process DWM cloaking may be denied. Preserve the app's own
        // region and replace it with an empty region until the tab returns.
        let original = Region::empty()?;
        let saved = (unsafe { GetWindowRgn(h, original.0) } != RGN_ERROR).then_some(original);
        let empty = Region::empty()?;
        if unsafe { SetWindowRgn(h, Some(empty.0), true) } == 0 {
            return None;
        }
        // On success Windows owns the region.
        std::mem::forget(empty);
        Some(Self::Clipped(saved))
    }

    pub fn remove(&mut self, h: HWND) -> bool {
        match self {
            Self::Cloaked => cloak(h, false),
            Self::Clipped(original) => {
                if unsafe { SetWindowRgn(h, original.as_ref().map(|r| r.0), true) } == 0 {
                    return false;
                }
                if let Some(region) = original.take() {
                    std::mem::forget(region);
                }
                true
            }
        }
    }
}
