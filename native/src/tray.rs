//! Notification icon owned by the main window, on the winit UI thread.
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use windows_sys::Win32::{
    Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM},
    System::LibraryLoader::GetModuleHandleW,
    UI::{Shell::*, WindowsAndMessaging::*},
};
use windows_sys::core::w;

const CALLBACK: u32 = WM_APP + 0x415;
const ID: usize = 1;

fn notify(hwnd: HWND, action: NOTIFY_ICON_MESSAGE) -> bool {
    let mut data = NOTIFYICONDATAW {
        cbSize: size_of::<NOTIFYICONDATAW>() as u32,
        hWnd: hwnd,
        uID: ID as u32,
        ..Default::default()
    };
    // Resource 1 is the shared application icon embedded by build.rs.
    unsafe {
        if action == NIM_ADD {
            data.uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP;
            data.uCallbackMessage = CALLBACK;
            data.hIcon = LoadIconW(GetModuleHandleW(std::ptr::null()), 1usize as _);
            if data.hIcon.is_null() {
                return false;
            }
            for (dst, c) in data.szTip.iter_mut().zip(crate::APP_TITLE.encode_utf16()) {
                *dst = c;
            }
        }
        Shell_NotifyIconW(action, &data) != 0
    }
}

pub fn install(cc: &eframe::CreationContext<'_>) {
    let Ok(handle) = cc.window_handle() else {
        return;
    };
    let RawWindowHandle::Win32(win) = handle.as_raw() else {
        return;
    };
    let hwnd = win.hwnd.get() as HWND;
    crate::instance::mark_window(hwnd);
    // No borrowed app data crosses the window procedure boundary.
    unsafe {
        let restart = RegisterWindowMessageW(w!("TaskbarCreated"));
        if restart != 0
            && SetWindowSubclass(hwnd, Some(proc), ID, restart as usize) != 0
            && !notify(hwnd, NIM_ADD)
        {
            // Do not allow hiding if Explorer cannot provide a way back.
            RemoveWindowSubclass(hwnd, Some(proc), ID);
        }
    }
}

fn restore(hwnd: HWND) {
    unsafe {
        ShowWindow(
            hwnd,
            if IsIconic(hwnd) != 0 {
                SW_RESTORE
            } else {
                SW_SHOW
            },
        );
        SetForegroundWindow(hwnd);
    }
}

fn detach(hwnd: HWND) {
    unsafe {
        RemoveWindowSubclass(hwnd, Some(proc), ID);
    }
    notify(hwnd, NIM_DELETE);
}

fn menu(hwnd: HWND) {
    let mut point = POINT::default();
    let language = crate::i18n::language();
    let open = language.select("AirWind 열기", "Open AirWind");
    let quit = language.select("종료", "Exit");
    unsafe {
        let popup = CreatePopupMenu();
        if popup.is_null() {
            restore(hwnd);
            return;
        }
        for (id, label) in [(1, open), (2, quit)] {
            let text: Vec<u16> = label.encode_utf16().chain([0]).collect();
            AppendMenuW(popup, MF_STRING, id, text.as_ptr());
        }
        GetCursorPos(&mut point);
        SetForegroundWindow(hwnd);
        let choice = TrackPopupMenu(
            popup,
            TPM_RETURNCMD | TPM_RIGHTBUTTON | TPM_NONOTIFY,
            point.x,
            point.y,
            0,
            hwnd,
            std::ptr::null(),
        );
        DestroyMenu(popup);
        PostMessageW(hwnd, WM_NULL, 0, 0);
        match choice {
            1 => restore(hwnd),
            2 => {
                // Let eframe's normal close handler stop streaming and restore displays.
                detach(hwnd);
                restore(hwnd);
                PostMessageW(hwnd, WM_CLOSE, 0, 0);
            }
            _ => {}
        }
    }
}

unsafe extern "system" fn proc(
    hwnd: HWND,
    msg: u32,
    wp: WPARAM,
    lp: LPARAM,
    _: usize,
    restart: usize,
) -> LRESULT {
    match msg {
        WM_CLOSE => {
            unsafe {
                ShowWindow(hwnd, SW_HIDE);
            }
            return 0;
        }
        CALLBACK if wp == ID => {
            match lp as u32 {
                WM_LBUTTONUP | WM_LBUTTONDBLCLK => restore(hwnd),
                WM_RBUTTONUP => menu(hwnd),
                _ => {}
            }
            return 0;
        }
        WM_NCDESTROY => detach(hwnd),
        _ if msg == restart as u32 => {
            if !notify(hwnd, NIM_ADD) && !notify(hwnd, NIM_MODIFY) {
                detach(hwnd);
                restore(hwnd);
            }
        }
        _ => {}
    }
    unsafe { DefSubclassProc(hwnd, msg, wp, lp) }
}
