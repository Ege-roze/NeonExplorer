#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod browser;
mod chrome;
mod integration;
mod theme;
mod window;

use window::{
    AppWindow, WM_APP_CMD_BACK, WM_APP_CMD_CLOSE_TAB, WM_APP_CMD_FOCUS_ADDR,
    WM_APP_CMD_FOCUS_SEARCH, WM_APP_CMD_FORWARD, WM_APP_CMD_NEW_TAB, WM_APP_CMD_REFRESH,
    WM_APP_CMD_UP,
};
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::System::Ole::{OleInitialize, OleUninitialize};
use windows::Win32::UI::Controls::{
    InitCommonControlsEx, ICC_STANDARD_CLASSES, ICC_WIN95_CLASSES, INITCOMMONCONTROLSEX,
};
use windows::Win32::UI::HiDpi::{
    SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetKeyState, VK_CONTROL, VK_D, VK_F, VK_F5, VK_L, VK_LEFT, VK_MENU, VK_RIGHT, VK_T, VK_UP, VK_W,
};
use windows::Win32::UI::WindowsAndMessaging::{
    DispatchMessageW, GetMessageW, PostMessageW, TranslateMessage, MSG, WM_KEYDOWN, WM_SYSKEYDOWN,
};

fn main() {
    unsafe {
        // Per-Monitor DPI Awareness v2 for razor-sharp rendering on high-DPI displays
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);

        // Initialize OLE (STA) — required by IExplorerBrowser & native Shell Drag-and-Drop
        let ole_ok = OleInitialize(None).is_ok();

        // Initialize Win32 Common Controls
        let icc = INITCOMMONCONTROLSEX {
            dwSize: std::mem::size_of::<INITCOMMONCONTROLSEX>() as u32,
            dwICC: ICC_WIN95_CLASSES | ICC_STANDARD_CLASSES,
        };
        let _ = InitCommonControlsEx(&icc);

        let initial_path = std::env::args().nth(1);

        if let Ok(main_hwnd) = AppWindow::create(initial_path) {
            run_message_loop(main_hwnd);
        }

        if ole_ok {
            OleUninitialize();
        }
    }
}

unsafe fn run_message_loop(main_hwnd: HWND) {
    let mut msg = MSG::default();
    while GetMessageW(&mut msg, None, 0, 0).as_bool() {
        if handle_global_shortcut(main_hwnd, &msg) {
            continue;
        }
        let _ = TranslateMessage(&msg);
        DispatchMessageW(&msg);
    }
}

/// Intercepts tab & navigation shortcuts cleanly before dispatching to IExplorerBrowser,
/// leaving Copy/Cut/Paste/Undo/Rename/Delete/Arrows/Type-ahead 100% native to Windows Shell.
unsafe fn handle_global_shortcut(main_hwnd: HWND, msg: &MSG) -> bool {
    if msg.message != WM_KEYDOWN && msg.message != WM_SYSKEYDOWN {
        return false;
    }

    let vk = msg.wParam.0 as u16;
    let ctrl = (GetKeyState(VK_CONTROL.0 as i32) as u16 & 0x8000) != 0;
    let alt = (GetKeyState(VK_MENU.0 as i32) as u16 & 0x8000) != 0;

    let cmd = if ctrl && !alt && vk == VK_T.0 {
        Some(WM_APP_CMD_NEW_TAB)
    } else if ctrl && !alt && vk == VK_W.0 {
        Some(WM_APP_CMD_CLOSE_TAB)
    } else if (ctrl && !alt && vk == VK_L.0) || (alt && !ctrl && vk == VK_D.0) {
        Some(WM_APP_CMD_FOCUS_ADDR)
    } else if ctrl && !alt && vk == VK_F.0 {
        Some(WM_APP_CMD_FOCUS_SEARCH)
    } else if alt && !ctrl && vk == VK_LEFT.0 {
        Some(WM_APP_CMD_BACK)
    } else if alt && !ctrl && vk == VK_RIGHT.0 {
        Some(WM_APP_CMD_FORWARD)
    } else if alt && !ctrl && vk == VK_UP.0 {
        Some(WM_APP_CMD_UP)
    } else if !ctrl && !alt && vk == VK_F5.0 {
        Some(WM_APP_CMD_REFRESH)
    } else {
        None
    };

    if let Some(c) = cmd {
        let _ = PostMessageW(main_hwnd, c, WPARAM(0), LPARAM(0));
        return true;
    }
    false
}
