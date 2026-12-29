//! Standalone test process. Never open the interactive user's clipboard.
#![cfg(windows)]
use arboard::{Clipboard, SetExtWindows};
use std::ffi::c_void;
#[link(name = "user32")]
extern "system" {
    fn CreateWindowStationW(
        name: *const u16,
        flags: u32,
        access: u32,
        security: *const c_void,
    ) -> *mut c_void;
    fn SetProcessWindowStation(h: *mut c_void) -> i32;
    fn GetUserObjectInformationW(
        h: *mut c_void,
        i: i32,
        out: *mut u32,
        n: u32,
        needed: *mut u32,
    ) -> i32;
    fn GetProcessWindowStation() -> *mut c_void;
    fn GetClipboardSequenceNumber() -> u32;
    fn IsClipboardFormatAvailable(fmt: u32) -> i32;
    fn RegisterClipboardFormatA(s: *const u8) -> u32;
}
#[test]
#[ignore = "Requires permission to create a private, non-interactive Windows window station"]
fn isolated_clipboard() {
    unsafe {
        let old = GetProcessWindowStation();
        // CWF_CREATE_ONLY prevents reusing an existing station.
        let name: Vec<u16> = format!("LumoTest{:016X}\0", getrandom::u64().unwrap())
            .encode_utf16()
            .collect();
        let test = CreateWindowStationW(name.as_ptr(), 1, 0x26, std::ptr::null());
        assert!(
            !test.is_null() && old != test,
            "{}",
            std::io::Error::last_os_error()
        );
        let mut flags = [0u32; 3];
        assert_ne!(
            GetUserObjectInformationW(test, 1, flags.as_mut_ptr(), 12, std::ptr::null_mut()),
            0
        );
        assert_eq!(flags[2] & 1, 0, "Interactive station refused");
        assert_ne!(SetProcessWindowStation(test), 0);
        assert_eq!(GetProcessWindowStation(), test);
        let start = GetClipboardSequenceNumber();
        let mut cb = Clipboard::new().unwrap();
        cb.set_text("Test 1 📱".to_owned()).unwrap();
        assert_ne!(start, GetClipboardSequenceNumber());
        assert_eq!(cb.get_text().unwrap(), "Test 1 📱");
        assert_ne!(IsClipboardFormatAvailable(13), 0);
        let flag = RegisterClipboardFormatA(
            c"ExcludeClipboardContentFromMonitorProcessing"
                .as_ptr()
                .cast(),
        );
        assert_ne!(flag, 0);
        assert_eq!(IsClipboardFormatAvailable(flag), 0);
        cb.set().exclude_from_monitoring().text("Retour").unwrap();
        assert_eq!(cb.get_text().unwrap(), "Retour");
        assert_ne!(IsClipboardFormatAvailable(flag), 0);
    }
}
