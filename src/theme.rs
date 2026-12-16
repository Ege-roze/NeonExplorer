use windows::core::{PCSTR, PCWSTR};
use windows::Win32::Foundation::{BOOL, COLORREF, HWND, LPARAM, WPARAM};
use windows::Win32::Graphics::Dwm::{
    DwmSetWindowAttribute, DWMWA_BORDER_COLOR, DWMWA_USE_IMMERSIVE_DARK_MODE,
    DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND,
};
use windows::Win32::Graphics::Gdi::{
    RedrawWindow, RDW_ALLCHILDREN, RDW_ERASE, RDW_FRAME, RDW_INVALIDATE, RDW_UPDATENOW,
};
use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
use windows::Win32::System::Registry::{
    RegCloseKey, RegOpenKeyExW, RegQueryValueExW, HKEY, HKEY_CURRENT_USER, KEY_READ, REG_DWORD,
    REG_VALUE_TYPE,
};
use windows::Win32::UI::Controls::{SetWindowTheme, TVM_SETBKCOLOR, TVM_SETTEXTCOLOR};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumChildWindows, GetClassNameW, SendMessageW, WM_THEMECHANGED,
};

/// Converts (R, G, B) into Win32 GDI `COLORREF` (`0x00BBGGRR`).
pub const fn rgb(r: u8, g: u8, b: u8) -> COLORREF {
    COLORREF((r as u32) | ((g as u32) << 8) | ((b as u32) << 16))
}

/// Calm, flat Windows 11 File Explorer color palette (Dark & Light).
#[derive(Debug, Clone, Copy)]
pub struct Palette {
    pub dark: bool,
    pub tab_strip_bg: COLORREF,
    pub bar_bg: COLORREF,
    pub surface_bg: COLORREF,
    pub input_bg: COLORREF,
    pub hover_bg: COLORREF,
    pub active_bg: COLORREF,
    pub border: COLORREF,
    pub divider: COLORREF,
    pub text_primary: COLORREF,
    pub text_secondary: COLORREF,
    pub text_muted: COLORREF,
    pub close_hover: COLORREF,
    pub folder_yellow: COLORREF,
}

impl Palette {
    pub fn for_mode(dark: bool) -> Self {
        if dark {
            Self {
                dark: true,
                tab_strip_bg: rgb(24, 24, 24),
                bar_bg: rgb(32, 32, 32),
                surface_bg: rgb(25, 25, 25),
                input_bg: rgb(42, 42, 42),
                hover_bg: rgb(48, 48, 48),
                active_bg: rgb(58, 58, 58),
                border: rgb(60, 60, 60),
                divider: rgb(45, 45, 45),
                text_primary: rgb(242, 242, 242),
                text_secondary: rgb(188, 188, 188),
                text_muted: rgb(138, 138, 138),
                close_hover: rgb(196, 43, 28),
                folder_yellow: rgb(232, 186, 62),
            }
        } else {
            Self {
                dark: false,
                tab_strip_bg: rgb(232, 232, 232),
                bar_bg: rgb(243, 243, 243),
                surface_bg: rgb(255, 255, 255),
                input_bg: rgb(255, 255, 255),
                hover_bg: rgb(228, 228, 228),
                active_bg: rgb(216, 234, 250),
                border: rgb(212, 212, 212),
                divider: rgb(226, 226, 226),
                text_primary: rgb(26, 26, 26),
                text_secondary: rgb(90, 90, 90),
                text_muted: rgb(128, 128, 128),
                close_hover: rgb(196, 43, 28),
                folder_yellow: rgb(228, 178, 42),
            }
        }
    }
}

/// Reads the user's Windows Dark/Light mode setting (`HKCU\...\Personalize\AppsUseLightTheme`).
pub fn system_prefers_dark_mode() -> bool {
    let subkey: Vec<u16> =
        "Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize\0"
            .encode_utf16()
            .collect();
    let value_name: Vec<u16> = "AppsUseLightTheme\0".encode_utf16().collect();

    unsafe {
        let mut hkey = HKEY::default();
        if RegOpenKeyExW(
            HKEY_CURRENT_USER,
            PCWSTR(subkey.as_ptr()),
            0,
            KEY_READ,
            &mut hkey,
        )
        .is_err()
        {
            return true;
        }

        let mut data: u32 = 0;
        let mut size: u32 = std::mem::size_of::<u32>() as u32;
        let mut reg_type = REG_VALUE_TYPE::default();
        let ok = RegQueryValueExW(
            hkey,
            PCWSTR(value_name.as_ptr()),
            None,
            Some(&mut reg_type),
            Some(&mut data as *mut u32 as *mut u8),
            Some(&mut size),
        )
        .is_ok();
        let _ = RegCloseKey(hkey);

        if ok && reg_type == REG_DWORD {
            data == 0
        } else {
            true
        }
    }
}

/// Sets Win32 UxTheme preferred app mode (`ForceDark = 2` / `ForceLight = 3`),
/// refreshes the immersive color policy, and flushes menu themes.
pub fn init_app_dark_mode(dark: bool) {
    let dll: Vec<u16> = "uxtheme.dll\0".encode_utf16().collect();
    unsafe {
        if let Ok(hmod) = LoadLibraryW(PCWSTR(dll.as_ptr())) {
            // Ordinal 135: SetPreferredAppMode(PreferredAppMode) -> ForceDark=2, ForceLight=3
            if let Some(proc) = GetProcAddress(hmod, PCSTR(135usize as *const u8)) {
                let func: extern "system" fn(i32) -> i32 = std::mem::transmute(proc);
                let _ = func(if dark { 2 } else { 3 });
            }
            // Ordinal 104: RefreshImmersiveColorPolicyState()
            if let Some(proc) = GetProcAddress(hmod, PCSTR(104usize as *const u8)) {
                let func: extern "system" fn() = std::mem::transmute(proc);
                func();
            }
            // Ordinal 136: FlushMenuThemes()
            if let Some(proc) = GetProcAddress(hmod, PCSTR(136usize as *const u8)) {
                let func: extern "system" fn() = std::mem::transmute(proc);
                func();
            }
        }
    }
}

pub fn allow_dark_mode_for_window(hwnd: HWND, dark: bool) {
    let dll: Vec<u16> = "uxtheme.dll\0".encode_utf16().collect();
    unsafe {
        if let Ok(hmod) = LoadLibraryW(PCWSTR(dll.as_ptr())) {
            // Ordinal 133: AllowDarkModeForWindow(HWND, BOOL)
            if let Some(proc) = GetProcAddress(hmod, PCSTR(133usize as *const u8)) {
                let func: extern "system" fn(HWND, BOOL) -> BOOL = std::mem::transmute(proc);
                let _ = func(hwnd, BOOL(if dark { 1 } else { 0 }));
            }
        }
    }
}

/// Applies Windows 11 DWM rounded corners, immersive dark mode, and border color to a window.
pub fn apply_window_dwm_theme(hwnd: HWND, dark: bool) {
    let palette = Palette::for_mode(dark);
    allow_dark_mode_for_window(hwnd, dark);

    unsafe {
        let dark_val: BOOL = BOOL(if dark { 1 } else { 0 });
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_USE_IMMERSIVE_DARK_MODE,
            (&dark_val as *const BOOL) as *const _,
            std::mem::size_of::<BOOL>() as u32,
        );

        let corner = DWMWCP_ROUND;
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_WINDOW_CORNER_PREFERENCE,
            (&corner as *const _) as *const _,
            std::mem::size_of_val(&corner) as u32,
        );

        let border_color = palette.border;
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_BORDER_COLOR,
            (&border_color as *const COLORREF) as *const _,
            std::mem::size_of::<COLORREF>() as u32,
        );
    }
}

fn get_window_class(hwnd: HWND) -> String {
    let mut buf = [0u16; 128];
    unsafe {
        let len = GetClassNameW(hwnd, &mut buf);
        if len > 0 {
            String::from_utf16_lossy(&buf[..len as usize])
        } else {
            String::new()
        }
    }
}

fn set_theme_name(hwnd: HWND, name: &str) {
    let wide: Vec<u16> = name.encode_utf16().chain(std::iter::once(0)).collect();
    unsafe {
        let _ = SetWindowTheme(hwnd, PCWSTR(wide.as_ptr()), None);
    }
}

/// Applies class-aware Windows 11 dark/light visual styles to `IExplorerBrowser` controls.
///
/// Crucial Windows 11 rule:
/// - `DirectUIHWND` (`UIItemsView`) and `SysHeader32` MUST use `"DarkMode_ItemsView"` / `"ItemsView"`,
///   NEVER `"DarkMode_Explorer"`, otherwise Windows loses the `ItemsView` item-selection & hover
///   highlight styles and clicked files/apps appear unselected.
/// - `SysTreeView32` (Navigation Pane) uses `"DarkMode_Explorer"` / `"Explorer"` plus matching
///   background/text colors (`TVM_SETBKCOLOR` / `TVM_SETTEXTCOLOR`).
pub fn apply_explorer_tree_theme(root_hwnd: HWND, dark: bool) {
    unsafe extern "system" fn enum_cb(hwnd: HWND, lparam: LPARAM) -> BOOL {
        let is_dark = lparam.0 != 0;
        allow_dark_mode_for_window(hwnd, is_dark);

        let class = get_window_class(hwnd);
        match class.as_str() {
            // Details column header (`DarkMode_ItemsView::Header` / `ItemsView::Header` exist in aero.msstyles)
            "SysHeader32" => {
                set_theme_name(
                    hwnd,
                    if is_dark {
                        "DarkMode_ItemsView"
                    } else {
                        "ItemsView"
                    },
                );
            }
            // Navigation pane tree
            "SysTreeView32" => {
                set_theme_name(
                    hwnd,
                    if is_dark {
                        "DarkMode_Explorer"
                    } else {
                        "Explorer"
                    },
                );
                let bk = if is_dark { rgb(31, 31, 31) } else { rgb(255, 255, 255) };
                let fg = if is_dark { rgb(242, 242, 242) } else { rgb(26, 26, 26) };
                SendMessageW(hwnd, TVM_SETBKCOLOR, WPARAM(0), LPARAM(bk.0 as isize));
                SendMessageW(hwnd, TVM_SETTEXTCOLOR, WPARAM(0), LPARAM(fg.0 as isize));
            }
            // Scrollbars & classic controls
            "ScrollBar" | "SysListView32" | "ToolbarWindow32" | "Button" | "msctls_statusbar32" => {
                set_theme_name(
                    hwnd,
                    if is_dark {
                        "DarkMode_Explorer"
                    } else {
                        "Explorer"
                    },
                );
            }
            "Edit" | "ComboBox" => {
                set_theme_name(hwnd, if is_dark { "DarkMode_CFD" } else { "Explorer" });
            }
            _ => {
                // CRITICAL: Do NOT call SetWindowTheme on `DirectUIHWND`!
                // With SetPreferredAppMode + AllowDarkModeForWindow set before Initialize(),
                // Windows' shell32 CItemsView natively loads `DarkMode_ItemsView::ListView`
                // and `DarkMode::ItemsView` (dark) or `ItemsView::ListView` (light),
                // preserving the full Windows 11 selection & hover highlight brushes.
            }
        }

        SendMessageW(hwnd, WM_THEMECHANGED, WPARAM(0), LPARAM(0));
        BOOL(1)
    }

    allow_dark_mode_for_window(root_hwnd, dark);
    unsafe {
        let _ = EnumChildWindows(root_hwnd, Some(enum_cb), LPARAM(if dark { 1 } else { 0 }));
        let _ = RedrawWindow(
            root_hwnd,
            None,
            None,
            RDW_INVALIDATE | RDW_ERASE | RDW_ALLCHILDREN | RDW_FRAME | RDW_UPDATENOW,
        );
    }
}
