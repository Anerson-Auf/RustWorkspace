use windows::{
    Win32::{
        Foundation::HANDLE,
        System::{StationsAndDesktops::*, Threading::GetCurrentThreadId},
    },
    core::{HSTRING, Result},
};

pub const TEST_DESKTOP: &str = "RUSTWORKSPACE_TEST_DESKTOP";
pub const PREFIX: &str = "RustWorkspace-test-";
pub const ACCESS: u32 = DESKTOP_CREATEWINDOW.0
    | DESKTOP_CREATEMENU.0
    | DESKTOP_ENUMERATE.0
    | DESKTOP_HOOKCONTROL.0
    | DESKTOP_READOBJECTS.0
    | DESKTOP_WRITEOBJECTS.0;

fn verify(desk: HDESK, name: &str) -> Result<()> {
    let mut receives_input = 1u32;
    let mut actual = [0u16; 128];
    unsafe {
        GetUserObjectInformationW(
            HANDLE(desk.0),
            UOI_IO,
            Some((&raw mut receives_input).cast()),
            size_of_val(&receives_input) as _,
            None,
        )?;
        GetUserObjectInformationW(
            HANDLE(desk.0),
            UOI_NAME,
            Some(actual.as_mut_ptr().cast()),
            size_of_val(&actual) as _,
            None,
        )?;
    }
    assert_eq!(receives_input, 0, "test desktop is receiving input");
    assert!(
        actual
            .into_iter()
            .take_while(|c| *c != 0)
            .eq(name.encode_utf16())
    );
    Ok(())
}

// Each window thread must join the private desktop before its first UI call.
pub fn enter(name: &str) -> Result<()> {
    assert!(name.starts_with(PREFIX));
    unsafe {
        let desk = OpenDesktopW(
            &HSTRING::from(name),
            DESKTOP_CONTROL_FLAGS(0),
            false,
            ACCESS,
        )?;
        verify(desk, name)?;
        SetThreadDesktop(desk)?;
        verify(GetThreadDesktop(GetCurrentThreadId())?, name)
    }
}
