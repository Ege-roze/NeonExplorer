use crate::browser::{ExplorerTab, ViewPreset, WM_APP_NAV_COMPLETE};
use crate::chrome::{
    create_ui_font, paint_chrome, scale_px, ChromeLayout, ChromePaintState, HitTarget, TabVisual,
};
use crate::integration::{
    is_shell_menu_registered, normalize_user_path, open_in_terminal, set_shell_menu_registered,
    wide_null,
};
use crate::theme::{
    allow_dark_mode_for_window, apply_window_dwm_theme, init_app_dark_mode,
    system_prefers_dark_mode, Palette,
};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use windows::core::PCWSTR;
use windows::Win32::Foundation::{BOOL, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    BeginPaint, CreateSolidBrush, DeleteObject, EndPaint, InvalidateRect, ScreenToClient,
    SetBkColor, SetTextColor, UpdateWindow, HBRUSH, HDC, HFONT, PAINTSTRUCT,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Controls::{EM_SETCUEBANNER, EM_SETSEL};
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    SetFocus, TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT, VK_ESCAPE, VK_RETURN,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CallWindowProcW, CreateWindowExW, DefWindowProcW, DestroyWindow, GetClientRect,
    GetSystemMetrics, GetWindowLongPtrW, GetWindowTextLengthW, GetWindowTextW, IsZoomed,
    LoadCursorW, MessageBoxW, MoveWindow, PostMessageW, PostQuitMessage, RegisterClassExW,
    SendMessageW, SetWindowLongPtrW, SetWindowPos, SetWindowTextW, ShowWindow, CS_DBLCLKS,
    CS_HREDRAW, CS_VREDRAW, ES_AUTOHSCROLL, GWLP_USERDATA, GWLP_WNDPROC, HTBOTTOM, HTBOTTOMLEFT,
    HTBOTTOMRIGHT, HTCAPTION, HTCLIENT, HTLEFT, HTRIGHT, HTTOP, HTTOPLEFT, HTTOPRIGHT, IDC_ARROW,
    MB_ICONINFORMATION, MB_OK, MINMAXINFO, NCCALCSIZE_PARAMS, SM_CXPADDEDBORDER, SM_CXSIZEFRAME,
    SM_CYSIZEFRAME, SWP_FRAMECHANGED, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER, SW_MAXIMIZE,
    SW_MINIMIZE, SW_RESTORE, SW_SHOW, WINDOW_EX_STYLE, WINDOW_STYLE, WM_APP, WM_CLOSE,
    WM_CTLCOLOREDIT, WM_CTLCOLORSTATIC, WM_DESTROY, WM_DPICHANGED, WM_ERASEBKGND,
    WM_GETMINMAXINFO, WM_KEYDOWN, WM_LBUTTONDBLCLK, WM_LBUTTONUP, WM_MBUTTONUP, WM_MOUSEMOVE,
    WM_NCCALCSIZE, WM_NCHITTEST, WM_PAINT, WM_SETFONT, WM_SIZE, WM_XBUTTONDOWN, WNDCLASSEXW,
    WNDPROC, WS_CHILD, WS_CLIPCHILDREN, WS_OVERLAPPEDWINDOW, WS_VISIBLE, XBUTTON1, XBUTTON2,
};

const WM_MOUSELEAVE: u32 = 0x02A3;

pub const WM_APP_ADDR_SUBMIT: u32 = WM_APP + 20;
pub const WM_APP_SEARCH_SUBMIT: u32 = WM_APP + 21;
pub const WM_APP_FOCUS_VIEW: u32 = WM_APP + 22;
pub const WM_APP_CMD_NEW_TAB: u32 = WM_APP + 30;
pub const WM_APP_CMD_CLOSE_TAB: u32 = WM_APP + 31;
pub const WM_APP_CMD_FOCUS_ADDR: u32 = WM_APP + 32;
pub const WM_APP_CMD_FOCUS_SEARCH: u32 = WM_APP + 33;
pub const WM_APP_CMD_BACK: u32 = WM_APP + 34;
pub const WM_APP_CMD_FORWARD: u32 = WM_APP + 35;
pub const WM_APP_CMD_UP: u32 = WM_APP + 36;
pub const WM_APP_CMD_REFRESH: u32 = WM_APP + 37;

struct EditSubclassData {
    orig_proc: WNDPROC,
    main_hwnd: HWND,
    submit_msg: u32,
}

pub struct AppWindow {
    pub hwnd: HWND,
    pub addr_hwnd: HWND,
    pub search_hwnd: HWND,
    dpi: u32,
    dark_mode: Arc<AtomicBool>,
    palette: Palette,
    input_brush: HBRUSH,
    surface_brush: HBRUSH,
    edit_font: HFONT,
    tabs: Vec<ExplorerTab>,
    active_tab: usize,
    next_tab_id: usize,
    layout: ChromeLayout,
    hover: HitTarget,
    tracking_mouse: bool,
    shell_integrated: bool,
}

impl AppWindow {
    pub fn create(initial_path: Option<String>) -> Result<HWND, String> {
        let dark = system_prefers_dark_mode();
        init_app_dark_mode(dark);

        unsafe {
            let hinst = GetModuleHandleW(None).map_err(|e| format!("GetModuleHandleW: {}", e))?;
            let class_name = wide_null("NeonExplorerNativeWin32Class");

            let wc = WNDCLASSEXW {
                cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                style: CS_HREDRAW | CS_VREDRAW | CS_DBLCLKS,
                lpfnWndProc: Some(main_wnd_proc),
                hInstance: hinst.into(),
                hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
                lpszClassName: PCWSTR(class_name.as_ptr()),
                ..Default::default()
            };
            RegisterClassExW(&wc);

            let title = wide_null("Neon Explorer");
            let hwnd = CreateWindowExW(
                WINDOW_EX_STYLE(0),
                PCWSTR(class_name.as_ptr()),
                PCWSTR(title.as_ptr()),
                WS_OVERLAPPEDWINDOW | WS_CLIPCHILDREN,
                120,
                80,
                1280,
                800,
                None,
                None,
                hinst,
                None,
            )
            .map_err(|e| format!("CreateWindowExW failed: {}", e))?;

            let dpi = GetDpiForWindow(hwnd).max(96);
            let palette = Palette::for_mode(dark);
            let input_brush = CreateSolidBrush(palette.input_bg);
            let surface_brush = CreateSolidBrush(palette.surface_bg);
            let edit_font = create_ui_font(dpi, 13, false);

            // Apply DWM & UxTheme dark mode to main_hwnd BEFORE creating child controls / IExplorerBrowser
            apply_window_dwm_theme(hwnd, dark);

            let edit_class = wide_null("EDIT");
            let addr_hwnd = CreateWindowExW(
                WINDOW_EX_STYLE(0),
                PCWSTR(edit_class.as_ptr()),
                PCWSTR::null(),
                WS_CHILD | WS_VISIBLE | WINDOW_STYLE(ES_AUTOHSCROLL as u32),
                0,
                0,
                100,
                20,
                hwnd,
                None,
                hinst,
                None,
            )
            .map_err(|e| format!("CreateWindowExW(addr) failed: {}", e))?;

            let search_hwnd = CreateWindowExW(
                WINDOW_EX_STYLE(0),
                PCWSTR(edit_class.as_ptr()),
                PCWSTR::null(),
                WS_CHILD | WS_VISIBLE | WINDOW_STYLE(ES_AUTOHSCROLL as u32),
                0,
                0,
                100,
                20,
                hwnd,
                None,
                hinst,
                None,
            )
            .map_err(|e| format!("CreateWindowExW(search) failed: {}", e))?;

            SendMessageW(addr_hwnd, WM_SETFONT, WPARAM(edit_font.0 as usize), LPARAM(1));
            SendMessageW(search_hwnd, WM_SETFONT, WPARAM(edit_font.0 as usize), LPARAM(1));

            let addr_cue = wide_null("Type a path (e.g. C:\\Users, %USERPROFILE%, shell:RecycleBinFolder)");
            SendMessageW(addr_hwnd, EM_SETCUEBANNER, WPARAM(1), LPARAM(addr_cue.as_ptr() as isize));

            let search_cue = wide_null("Search folder (Enter)...");
            SendMessageW(
                search_hwnd,
                EM_SETCUEBANNER,
                WPARAM(1),
                LPARAM(search_cue.as_ptr() as isize),
            );

            subclass_edit(addr_hwnd, hwnd, WM_APP_ADDR_SUBMIT);
            subclass_edit(search_hwnd, hwnd, WM_APP_SEARCH_SUBMIT);
            allow_dark_mode_for_window(addr_hwnd, dark);
            allow_dark_mode_for_window(search_hwnd, dark);

            let mut client = RECT::default();
            let _ = GetClientRect(hwnd, &mut client);
            let layout = ChromeLayout::compute(
                client.right - client.left,
                client.bottom - client.top,
                dpi,
                1,
                false,
            );

            let dark_arc = Arc::new(AtomicBool::new(dark));

            let mut state = Box::new(AppWindow {
                hwnd,
                addr_hwnd,
                search_hwnd,
                dpi,
                dark_mode: Arc::clone(&dark_arc),
                palette,
                input_brush,
                surface_brush,
                edit_font,
                tabs: Vec::new(),
                active_tab: 0,
                next_tab_id: 1,
                layout,
                hover: HitTarget::None,
                tracking_mouse: false,
                shell_integrated: is_shell_menu_registered(),
            });

            state.open_new_tab(initial_path.as_deref());
            if let Some(tab) = state.active() {
                tab.focus_view();
            }

            SetWindowLongPtrW(hwnd, GWLP_USERDATA, Box::into_raw(state) as isize);

            // Force WM_NCCALCSIZE to take effect before showing
            let _ = SetWindowPos(
                hwnd,
                None,
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_FRAMECHANGED,
            );

            let _ = ShowWindow(hwnd, SW_SHOW);
            let _ = UpdateWindow(hwnd);
            Ok(hwnd)
        }
    }

    fn open_new_tab(&mut self, initial_path: Option<&str>) {
        let id = self.next_tab_id;
        self.next_tab_id += 1;

        if let Some(prev) = self.tabs.get(self.active_tab) {
            prev.set_visible(false);
        }

        if let Ok(tab) = ExplorerTab::create(
            id,
            self.hwnd,
            self.layout.browser_rect,
            Arc::clone(&self.dark_mode),
            initial_path,
        ) {
            tab.set_visible(true);
            tab.focus_view();
            self.tabs.push(tab);
            self.active_tab = self.tabs.len() - 1;
            self.relayout();
            self.sync_address_bar_from_active();
            self.invalidate_chrome();
        }
    }

    fn switch_tab(&mut self, idx: usize) {
        if idx >= self.tabs.len() || idx == self.active_tab {
            return;
        }
        if let Some(prev) = self.tabs.get(self.active_tab) {
            prev.set_visible(false);
        }
        self.active_tab = idx;
        if let Some(cur) = self.tabs.get(self.active_tab) {
            cur.set_bounds(self.layout.browser_rect);
            cur.set_visible(true);
            cur.focus_view();
        }
        self.sync_address_bar_from_active();
        self.invalidate_chrome();
    }

    fn close_tab(&mut self, idx: usize) {
        if self.tabs.len() <= 1 {
            unsafe {
                let _ = PostMessageW(self.hwnd, WM_CLOSE, WPARAM(0), LPARAM(0));
            }
            return;
        }
        if idx >= self.tabs.len() {
            return;
        }
        let removed = self.tabs.remove(idx);
        removed.destroy();

        if self.active_tab >= self.tabs.len() {
            self.active_tab = self.tabs.len() - 1;
        } else if idx < self.active_tab {
            self.active_tab = self.active_tab.saturating_sub(1);
        }
        if let Some(cur) = self.tabs.get(self.active_tab) {
            cur.set_bounds(self.layout.browser_rect);
            cur.set_visible(true);
        }
        self.relayout();
        self.sync_address_bar_from_active();
        self.invalidate_chrome();
    }

    fn active(&self) -> Option<&ExplorerTab> {
        self.tabs.get(self.active_tab)
    }

    fn active_mut(&mut self) -> Option<&mut ExplorerTab> {
        self.tabs.get_mut(self.active_tab)
    }

    fn relayout(&mut self) {
        unsafe {
            let mut rc = RECT::default();
            let _ = GetClientRect(self.hwnd, &mut rc);
            let w = (rc.right - rc.left).max(1);
            let h = (rc.bottom - rc.top).max(1);
            let zoomed = IsZoomed(self.hwnd).as_bool();

            self.layout = ChromeLayout::compute(w, h, self.dpi, self.tabs.len(), zoomed);

            let ae = self.layout.addr_edit;
            let _ = MoveWindow(
                self.addr_hwnd,
                ae.left,
                ae.top,
                (ae.right - ae.left).max(4),
                (ae.bottom - ae.top).max(4),
                true,
            );

            let se = self.layout.search_edit;
            let _ = MoveWindow(
                self.search_hwnd,
                se.left,
                se.top,
                (se.right - se.left).max(4),
                (se.bottom - se.top).max(4),
                true,
            );

            if let Some(tab) = self.tabs.get(self.active_tab) {
                tab.set_bounds(self.layout.browser_rect);
            }
        }
    }

    fn sync_address_bar_from_active(&self) {
        let text = self
            .active()
            .map(|t| {
                let p = t.current_path();
                if p.is_empty() {
                    t.title()
                } else {
                    p
                }
            })
            .unwrap_or_default();
        let wide = wide_null(&text);
        unsafe {
            let _ = SetWindowTextW(self.addr_hwnd, PCWSTR(wide.as_ptr()));
        }
    }

    fn invalidate_chrome(&self) {
        unsafe {
            let mut rc = RECT::default();
            let _ = GetClientRect(self.hwnd, &mut rc);
            rc.bottom = self.layout.total_top_h;
            let _ = InvalidateRect(self.hwnd, Some(&rc), false);
        }
    }

    fn toggle_theme(&mut self) {
        let next = !self.dark_mode.load(Ordering::Relaxed);
        self.dark_mode.store(next, Ordering::Relaxed);
        self.palette = Palette::for_mode(next);

        init_app_dark_mode(next);
        apply_window_dwm_theme(self.hwnd, next);
        allow_dark_mode_for_window(self.addr_hwnd, next);
        allow_dark_mode_for_window(self.search_hwnd, next);

        unsafe {
            let _ = DeleteObject(self.input_brush);
            let _ = DeleteObject(self.surface_brush);
            self.input_brush = CreateSolidBrush(self.palette.input_bg);
            self.surface_brush = CreateSolidBrush(self.palette.surface_bg);
            let _ = SetWindowPos(
                self.hwnd,
                None,
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_FRAMECHANGED,
            );
            let _ = InvalidateRect(self.addr_hwnd, None, true);
            let _ = InvalidateRect(self.search_hwnd, None, true);
        }

        // Cleanly rebuild each tab's IExplorerBrowser under the new PreferredAppMode so
        // DirectUIHWND (UIItemsView), headers, scrollbars, and navigation tree match 100%.
        let old_tabs = std::mem::take(&mut self.tabs);
        let active_idx = self.active_tab;
        let rect = self.layout.browser_rect;
        let mut rebuilt = Vec::with_capacity(old_tabs.len());
        for (idx, tab) in old_tabs.into_iter().enumerate() {
            let vis = idx == active_idx;
            if let Ok(new_tab) =
                tab.recreate_for_theme(self.hwnd, rect, Arc::clone(&self.dark_mode), vis)
            {
                rebuilt.push(new_tab);
            }
        }
        self.tabs = rebuilt;
        if self.active_tab >= self.tabs.len() && !self.tabs.is_empty() {
            self.active_tab = self.tabs.len() - 1;
        }
        self.relayout();
        self.sync_address_bar_from_active();
        self.invalidate_chrome();
    }

    fn handle_click(&mut self, target: HitTarget) {
        match target {
            HitTarget::Tab(idx) => self.switch_tab(idx),
            HitTarget::TabClose(idx) => self.close_tab(idx),
            HitTarget::NewTab => self.open_new_tab(None),
            HitTarget::ThemeToggle => self.toggle_theme(),
            HitTarget::Minimize => unsafe {
                let _ = ShowWindow(self.hwnd, SW_MINIMIZE);
            },
            HitTarget::Maximize => unsafe {
                let cmd = if IsZoomed(self.hwnd).as_bool() {
                    SW_RESTORE
                } else {
                    SW_MAXIMIZE
                };
                let _ = ShowWindow(self.hwnd, cmd);
            },
            HitTarget::Close => unsafe {
                let _ = PostMessageW(self.hwnd, WM_CLOSE, WPARAM(0), LPARAM(0));
            },
            HitTarget::Back => {
                if let Some(t) = self.active() {
                    t.go_back();
                }
            }
            HitTarget::Forward => {
                if let Some(t) = self.active() {
                    t.go_forward();
                }
            }
            HitTarget::Up => {
                if let Some(t) = self.active() {
                    t.go_up();
                }
            }
            HitTarget::Refresh => {
                if let Some(t) = self.active() {
                    t.refresh();
                }
            }
            HitTarget::ViewCycle => {
                if let Some(t) = self.active_mut() {
                    t.cycle_view_mode();
                }
                self.invalidate_chrome();
            }
            HitTarget::DetailsToggle => {
                if let Some(t) = self.active() {
                    t.toggle_details_pane();
                }
                self.invalidate_chrome();
            }
            HitTarget::PreviewToggle => {
                if let Some(t) = self.active() {
                    t.toggle_preview_pane();
                }
                self.invalidate_chrome();
            }
            HitTarget::Terminal => {
                let dir = self.active().map(|t| t.current_path()).unwrap_or_default();
                open_in_terminal(&dir);
            }
            HitTarget::ShellIntegrate => {
                let target_state = !self.shell_integrated;
                match set_shell_menu_registered(target_state) {
                    Ok(_) => {
                        self.shell_integrated = target_state;
                        let msg = if target_state {
                            "Per-user Windows context menu entry 'Open in Neon Explorer' registered under HKCU (no system files modified)."
                        } else {
                            "Removed 'Open in Neon Explorer' from your HKCU folder context menu."
                        };
                        let m = wide_null(msg);
                        let t = wide_null("Neon Explorer — OS Integration");
                        unsafe {
                            MessageBoxW(
                                self.hwnd,
                                PCWSTR(m.as_ptr()),
                                PCWSTR(t.as_ptr()),
                                MB_OK | MB_ICONINFORMATION,
                            );
                        }
                    }
                    Err(e) => {
                        let m = wide_null(&e);
                        let t = wide_null("Neon Explorer");
                        unsafe {
                            MessageBoxW(self.hwnd, PCWSTR(m.as_ptr()), PCWSTR(t.as_ptr()), MB_OK);
                        }
                    }
                }
                self.invalidate_chrome();
            }
            HitTarget::CaptionDrag | HitTarget::None => {}
        }
    }

    fn paint(&self) {
        unsafe {
            let mut ps = PAINTSTRUCT::default();
            let hdc = BeginPaint(self.hwnd, &mut ps);

            let mut rc = RECT::default();
            let _ = GetClientRect(self.hwnd, &mut rc);
            let zoomed = IsZoomed(self.hwnd).as_bool();

            let tab_visuals: Vec<TabVisual> = self
                .tabs
                .iter()
                .enumerate()
                .map(|(i, t)| TabVisual {
                    title: t.title(),
                    active: i == self.active_tab,
                })
                .collect();

            let view_preset = self
                .active()
                .map(|t| t.view_preset)
                .unwrap_or(ViewPreset::Details);
            let details_active = self
                .active()
                .map(|t| t.panes.details_pane.load(Ordering::Relaxed))
                .unwrap_or(false);
            let preview_active = self
                .active()
                .map(|t| t.panes.preview_pane.load(Ordering::Relaxed))
                .unwrap_or(false);

            let state = ChromePaintState {
                layout: &self.layout,
                tabs: &tab_visuals,
                hover: self.hover,
                palette: &self.palette,
                dpi: self.dpi,
                is_maximized: zoomed,
                view_preset,
                details_active,
                preview_active,
                shell_integrated: self.shell_integrated,
            };

            paint_chrome(hdc, rc.right - rc.left, &state);
            let _ = EndPaint(self.hwnd, &ps);
        }
    }

    fn on_destroy(&mut self) {
        for tab in self.tabs.drain(..) {
            tab.destroy();
        }
        unsafe {
            let _ = DeleteObject(self.input_brush);
            let _ = DeleteObject(self.surface_brush);
            let _ = DeleteObject(self.edit_font);
        }
    }
}

fn read_edit_text(hwnd: HWND) -> String {
    unsafe {
        let len = GetWindowTextLengthW(hwnd);
        if len <= 0 {
            return String::new();
        }
        let mut buf = vec![0u16; (len + 1) as usize];
        let copied = GetWindowTextW(hwnd, &mut buf);
        String::from_utf16_lossy(&buf[..copied as usize])
    }
}

unsafe fn subclass_edit(edit_hwnd: HWND, main_hwnd: HWND, submit_msg: u32) {
    let prev = GetWindowLongPtrW(edit_hwnd, GWLP_WNDPROC);
    let orig_proc: WNDPROC = std::mem::transmute(prev);
    let data = Box::new(EditSubclassData {
        orig_proc,
        main_hwnd,
        submit_msg,
    });
    SetWindowLongPtrW(edit_hwnd, GWLP_USERDATA, Box::into_raw(data) as isize);
    SetWindowLongPtrW(
        edit_hwnd,
        GWLP_WNDPROC,
        edit_subclass_proc as *const () as usize as isize,
    );
}

unsafe extern "system" fn edit_subclass_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut EditSubclassData;
    if ptr.is_null() {
        return DefWindowProcW(hwnd, msg, wparam, lparam);
    }
    let data = &*ptr;
    let orig = data.orig_proc;

    if msg == WM_KEYDOWN {
        let vk = wparam.0 as u16;
        if vk == VK_RETURN.0 {
            let _ = PostMessageW(data.main_hwnd, data.submit_msg, WPARAM(0), LPARAM(0));
            return LRESULT(0);
        }
        if vk == VK_ESCAPE.0 {
            let _ = PostMessageW(data.main_hwnd, WM_APP_FOCUS_VIEW, WPARAM(0), LPARAM(0));
            return LRESULT(0);
        }
    }

    if msg == WM_DESTROY {
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
        let _ = Box::from_raw(ptr);
    }

    CallWindowProcW(orig, hwnd, msg, wparam, lparam)
}

unsafe extern "system" fn main_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let state_ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut AppWindow;

    match msg {
        WM_NCCALCSIZE => {
            if wparam.0 != 0 {
                if IsZoomed(hwnd).as_bool() {
                    let params = &mut *(lparam.0 as *mut NCCALCSIZE_PARAMS);
                    let pad = GetSystemMetrics(SM_CXPADDEDBORDER);
                    let fx = GetSystemMetrics(SM_CXSIZEFRAME) + pad;
                    let fy = GetSystemMetrics(SM_CYSIZEFRAME) + pad;
                    params.rgrc[0].left += fx;
                    params.rgrc[0].top += fy;
                    params.rgrc[0].right -= fx;
                    params.rgrc[0].bottom -= fy;
                }
                return LRESULT(0);
            }
            return DefWindowProcW(hwnd, msg, wparam, lparam);
        }

        WM_NCHITTEST => {
            if !state_ptr.is_null() {
                let state = &*state_ptr;
                let mut pt = POINT {
                    x: (lparam.0 & 0xFFFF) as i16 as i32,
                    y: ((lparam.0 >> 16) & 0xFFFF) as i16 as i32,
                };
                let _ = ScreenToClient(hwnd, &mut pt);

                let mut rc = RECT::default();
                let _ = GetClientRect(hwnd, &mut rc);

                if !IsZoomed(hwnd).as_bool() {
                    let border = scale_px(6, state.dpi);
                    let left = pt.x < border;
                    let right = pt.x >= rc.right - border;
                    let top = pt.y < border;
                    let bottom = pt.y >= rc.bottom - border;

                    if top && left {
                        return LRESULT(HTTOPLEFT as isize);
                    }
                    if top && right {
                        return LRESULT(HTTOPRIGHT as isize);
                    }
                    if bottom && left {
                        return LRESULT(HTBOTTOMLEFT as isize);
                    }
                    if bottom && right {
                        return LRESULT(HTBOTTOMRIGHT as isize);
                    }
                    if left {
                        return LRESULT(HTLEFT as isize);
                    }
                    if right {
                        return LRESULT(HTRIGHT as isize);
                    }
                    if top {
                        return LRESULT(HTTOP as isize);
                    }
                    if bottom {
                        return LRESULT(HTBOTTOM as isize);
                    }
                }

                if state.layout.hit_test(pt) == HitTarget::CaptionDrag {
                    return LRESULT(HTCAPTION as isize);
                }
                return LRESULT(HTCLIENT as isize);
            }
        }

        WM_GETMINMAXINFO => {
            let mmi = &mut *(lparam.0 as *mut MINMAXINFO);
            mmi.ptMinTrackSize.x = 760;
            mmi.ptMinTrackSize.y = 480;
            return LRESULT(0);
        }

        WM_ERASEBKGND => {
            return LRESULT(1);
        }

        WM_SIZE => {
            if !state_ptr.is_null() {
                let state = &mut *state_ptr;
                state.relayout();
                state.invalidate_chrome();
            }
            return LRESULT(0);
        }

        WM_DPICHANGED => {
            if !state_ptr.is_null() {
                let state = &mut *state_ptr;
                state.dpi = (wparam.0 & 0xFFFF) as u32;
                let _ = DeleteObject(state.edit_font);
                state.edit_font = create_ui_font(state.dpi, 13, false);
                SendMessageW(
                    state.addr_hwnd,
                    WM_SETFONT,
                    WPARAM(state.edit_font.0 as usize),
                    LPARAM(1),
                );
                SendMessageW(
                    state.search_hwnd,
                    WM_SETFONT,
                    WPARAM(state.edit_font.0 as usize),
                    LPARAM(1),
                );
                let suggested = &*(lparam.0 as *const RECT);
                let _ = SetWindowPos(
                    hwnd,
                    None,
                    suggested.left,
                    suggested.top,
                    suggested.right - suggested.left,
                    suggested.bottom - suggested.top,
                    SWP_NOZORDER,
                );
                state.relayout();
                state.invalidate_chrome();
            }
            return LRESULT(0);
        }

        WM_PAINT => {
            if !state_ptr.is_null() {
                let state = &*state_ptr;
                state.paint();
                return LRESULT(0);
            }
        }

        WM_CTLCOLOREDIT => {
            if !state_ptr.is_null() {
                let state = &*state_ptr;
                let hdc = HDC(wparam.0 as *mut _);
                SetTextColor(hdc, state.palette.text_primary);
                SetBkColor(hdc, state.palette.input_bg);
                return LRESULT(state.input_brush.0 as isize);
            }
        }

        WM_CTLCOLORSTATIC => {
            if !state_ptr.is_null() {
                let state = &*state_ptr;
                let hdc = HDC(wparam.0 as *mut _);
                SetBkColor(hdc, state.palette.surface_bg);
                return LRESULT(state.surface_brush.0 as isize);
            }
        }

        WM_MOUSEMOVE => {
            if !state_ptr.is_null() {
                let state = &mut *state_ptr;
                if !state.tracking_mouse {
                    let mut tme = TRACKMOUSEEVENT {
                        cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
                        dwFlags: TME_LEAVE,
                        hwndTrack: hwnd,
                        dwHoverTime: 0,
                    };
                    let _ = TrackMouseEvent(&mut tme);
                    state.tracking_mouse = true;
                }
                let pt = POINT {
                    x: (lparam.0 & 0xFFFF) as i16 as i32,
                    y: ((lparam.0 >> 16) & 0xFFFF) as i16 as i32,
                };
                let next_hover = state.layout.hit_test(pt);
                if next_hover != state.hover {
                    state.hover = next_hover;
                    state.invalidate_chrome();
                }
            }
            return LRESULT(0);
        }

        WM_MOUSELEAVE => {
            if !state_ptr.is_null() {
                let state = &mut *state_ptr;
                state.tracking_mouse = false;
                if state.hover != HitTarget::None {
                    state.hover = HitTarget::None;
                    state.invalidate_chrome();
                }
            }
            return LRESULT(0);
        }

        WM_LBUTTONUP => {
            if !state_ptr.is_null() {
                let state = &mut *state_ptr;
                let pt = POINT {
                    x: (lparam.0 & 0xFFFF) as i16 as i32,
                    y: ((lparam.0 >> 16) & 0xFFFF) as i16 as i32,
                };
                let target = state.layout.hit_test(pt);
                state.handle_click(target);
            }
            return LRESULT(0);
        }

        WM_LBUTTONDBLCLK => {
            if !state_ptr.is_null() {
                let state = &*state_ptr;
                let pt = POINT {
                    x: (lparam.0 & 0xFFFF) as i16 as i32,
                    y: ((lparam.0 >> 16) & 0xFFFF) as i16 as i32,
                };
                if state.layout.hit_test(pt) == HitTarget::CaptionDrag {
                    let cmd = if IsZoomed(hwnd).as_bool() {
                        SW_RESTORE
                    } else {
                        SW_MAXIMIZE
                    };
                    let _ = ShowWindow(hwnd, cmd);
                }
            }
            return LRESULT(0);
        }

        WM_MBUTTONUP => {
            if !state_ptr.is_null() {
                let state = &mut *state_ptr;
                let pt = POINT {
                    x: (lparam.0 & 0xFFFF) as i16 as i32,
                    y: ((lparam.0 >> 16) & 0xFFFF) as i16 as i32,
                };
                if let HitTarget::Tab(idx) | HitTarget::TabClose(idx) = state.layout.hit_test(pt) {
                    state.close_tab(idx);
                }
            }
            return LRESULT(0);
        }

        WM_XBUTTONDOWN => {
            if !state_ptr.is_null() {
                let state = &*state_ptr;
                let xbtn = ((wparam.0 >> 16) & 0xFFFF) as u16;
                if let Some(tab) = state.active() {
                    if xbtn == XBUTTON1 {
                        tab.go_back();
                    } else if xbtn == XBUTTON2 {
                        tab.go_forward();
                    }
                }
                return LRESULT(BOOL(1).0 as isize);
            }
        }

        WM_APP_NAV_COMPLETE => {
            if !state_ptr.is_null() {
                let state = &*state_ptr;
                let tab_id = wparam.0;
                if state.active().map(|t| t.id) == Some(tab_id) {
                    state.sync_address_bar_from_active();
                }
                state.invalidate_chrome();
            }
            return LRESULT(0);
        }

        WM_APP_ADDR_SUBMIT => {
            if !state_ptr.is_null() {
                let state = &*state_ptr;
                let raw = read_edit_text(state.addr_hwnd);
                let norm = normalize_user_path(&raw);
                if let Some(tab) = state.active() {
                    if norm.is_empty() || norm.eq_ignore_ascii_case("this pc") {
                        let _ = tab.navigate_computer();
                    } else if tab.navigate_to_path(&norm).is_err() {
                        state.sync_address_bar_from_active();
                    }
                    tab.focus_view();
                }
            }
            return LRESULT(0);
        }

        WM_APP_SEARCH_SUBMIT => {
            if !state_ptr.is_null() {
                let state = &*state_ptr;
                let query = read_edit_text(state.search_hwnd);
                if let Some(tab) = state.active() {
                    let _ = tab.navigate_search(&query);
                    tab.focus_view();
                }
            }
            return LRESULT(0);
        }

        WM_APP_FOCUS_VIEW => {
            if !state_ptr.is_null() {
                let state = &*state_ptr;
                if let Some(tab) = state.active() {
                    tab.focus_view();
                }
            }
            return LRESULT(0);
        }

        WM_APP_CMD_NEW_TAB => {
            if !state_ptr.is_null() {
                (*state_ptr).open_new_tab(None);
            }
            return LRESULT(0);
        }
        WM_APP_CMD_CLOSE_TAB => {
            if !state_ptr.is_null() {
                let state = &mut *state_ptr;
                let idx = state.active_tab;
                state.close_tab(idx);
            }
            return LRESULT(0);
        }
        WM_APP_CMD_FOCUS_ADDR => {
            if !state_ptr.is_null() {
                let state = &*state_ptr;
                let _ = SetFocus(state.addr_hwnd);
                SendMessageW(state.addr_hwnd, EM_SETSEL, WPARAM(0), LPARAM(-1));
            }
            return LRESULT(0);
        }
        WM_APP_CMD_FOCUS_SEARCH => {
            if !state_ptr.is_null() {
                let state = &*state_ptr;
                let _ = SetFocus(state.search_hwnd);
                SendMessageW(state.search_hwnd, EM_SETSEL, WPARAM(0), LPARAM(-1));
            }
            return LRESULT(0);
        }
        WM_APP_CMD_BACK => {
            if !state_ptr.is_null() {
                if let Some(t) = (*state_ptr).active() {
                    t.go_back();
                }
            }
            return LRESULT(0);
        }
        WM_APP_CMD_FORWARD => {
            if !state_ptr.is_null() {
                if let Some(t) = (*state_ptr).active() {
                    t.go_forward();
                }
            }
            return LRESULT(0);
        }
        WM_APP_CMD_UP => {
            if !state_ptr.is_null() {
                if let Some(t) = (*state_ptr).active() {
                    t.go_up();
                }
            }
            return LRESULT(0);
        }
        WM_APP_CMD_REFRESH => {
            if !state_ptr.is_null() {
                if let Some(t) = (*state_ptr).active() {
                    t.refresh();
                }
            }
            return LRESULT(0);
        }

        WM_CLOSE => {
            let _ = DestroyWindow(hwnd);
            return LRESULT(0);
        }

        WM_DESTROY => {
            if !state_ptr.is_null() {
                SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
                let mut boxed = Box::from_raw(state_ptr);
                boxed.on_destroy();
            }
            PostQuitMessage(0);
            return LRESULT(0);
        }

        _ => {}
    }

    DefWindowProcW(hwnd, msg, wparam, lparam)
}
