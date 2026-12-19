//! One native window per Windows login session, including different build paths.
#[cfg(windows)]
mod windows {
    use windows_sys::{
        Win32::{
            Foundation::{CloseHandle, ERROR_ALREADY_EXISTS, GetLastError, HANDLE, HWND, LPARAM},
            System::Threading::CreateMutexW,
            UI::WindowsAndMessaging::{
                EnumWindows, FindWindowW, GetPropW, IsIconic, IsWindowVisible, SW_RESTORE,
                SetForegroundWindow, SetPropW, ShowWindowAsync,
            },
        },
        core::w,
    };
    pub struct Guard(HANDLE);
    impl Drop for Guard {
        fn drop(&mut self) {
            unsafe {
                CloseHandle(self.0);
            }
        }
    }
    // The visible title includes the version. Keep discovery independent of upgrades.
    const MARKER: windows_sys::core::PCWSTR = w!("AirWind.Native.MainWindow");
    pub fn mark_window(hwnd: HWND) {
        unsafe {
            SetPropW(hwnd, MARKER, hwnd);
        }
    }
    unsafe extern "system" fn find_window(hwnd: HWND, dest: LPARAM) -> i32 {
        unsafe {
            if GetPropW(hwnd, MARKER) == hwnd {
                // EnumWindows is synchronous and dest points to its caller's local HWND.
                *(dest as *mut HWND) = hwnd;
                return 0;
            }
        }
        1
    }
    fn focus_existing() -> bool {
        unsafe {
            let mut window: HWND = std::ptr::null_mut();
            EnumWindows(Some(find_window), (&raw mut window) as LPARAM);
            if window.is_null() {
                // Up to 1.0.5 the title was fixed and no marker was registered.
                window = FindWindowW(std::ptr::null(), w!("AirWind"));
            }
            if window.is_null() {
                return false;
            }
            if IsIconic(window) != 0 || IsWindowVisible(window) == 0 {
                ShowWindowAsync(window, SW_RESTORE);
            }
            SetForegroundWindow(window);
        }
        true
    }
    pub fn acquire() -> Option<Guard> {
        unsafe {
            let handle = CreateMutexW(
                std::ptr::null(),
                0,
                w!("Local\\AirWind.Native.SingleInstance"),
            );
            let exists = GetLastError() == ERROR_ALREADY_EXISTS;
            if handle.is_null() {
                return None;
            }
            if exists {
                CloseHandle(handle);
                // The first process may still be constructing its window.
                for _ in 0..20 {
                    if focus_existing() {
                        break;
                    }
                    std::thread::sleep(std::time::Duration::from_millis(100));
                }
                return None;
            }
            // Also recognize older builds that predate the named mutex.
            if focus_existing() {
                CloseHandle(handle);
                return None;
            }
            Some(Guard(handle))
        }
    }
}
#[cfg(windows)]
pub use windows::{acquire, mark_window};
#[cfg(not(windows))]
pub fn acquire() -> Option<()> {
    Some(())
}
