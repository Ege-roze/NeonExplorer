use crate::integration::wide_null;
use crate::theme::{allow_dark_mode_for_window, apply_explorer_tree_theme};
use std::ffi::c_void;
use std::ptr;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use windows::core::{implement, Interface, GUID, PCWSTR};
use windows::Win32::Foundation::{E_NOINTERFACE, HWND, LPARAM, RECT, WPARAM};
use windows::Win32::System::Com::{
    CoCreateInstance, CoTaskMemFree, IServiceProvider, IServiceProvider_Impl, CLSCTX_INPROC_SERVER,
};
use windows::Win32::System::Ole::IObjectWithSite;
use windows::Win32::UI::Shell::Common::ITEMIDLIST;
use windows::Win32::UI::Shell::{
    EP_AdvQueryPane, EP_Commands, EP_DetailsPane, EP_NavPane, EP_PreviewPane, EP_QueryPane,
    EP_StatusBar, ExplorerBrowser, FOLDERID_ComputerFolder, FOLDERSETTINGS, FVM_DETAILS, FVM_ICON,
    FVM_TILE, FWF_SHOWSELALWAYS, IExplorerBrowser, IExplorerBrowserEvents,
    IExplorerBrowserEvents_Impl, IExplorerPaneVisibility, IExplorerPaneVisibility_Impl, IFolderView2,
    IShellView, SHGetKnownFolderIDList, SHGetNameFromIDList, SHParseDisplayName,
    EBO_ALWAYSNAVIGATE, EBO_SHOWFRAMES, EPS_DEFAULT_OFF, EPS_DEFAULT_ON, EPS_DONTCARE, EPS_FORCE,
    SBSP_ABSOLUTE, SBSP_NAVIGATEBACK, SBSP_NAVIGATEFORWARD, SBSP_PARENT,
    SIGDN_DESKTOPABSOLUTEPARSING, SIGDN_FILESYSPATH, SIGDN_NORMALDISPLAY, SVUIA_ACTIVATE_FOCUS,
    ILFree,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DestroyWindow, MoveWindow, PostMessageW, ShowWindow, SW_HIDE, SW_SHOW,
    WINDOW_EX_STYLE, WM_APP, WS_CHILD, WS_CLIPCHILDREN, WS_CLIPSIBLINGS,
};

/// Posted to the main window whenever a tab's `IExplorerBrowser` finishes navigating.
pub const WM_APP_NAV_COMPLETE: u32 = WM_APP + 10;

/// SID_ExplorerPaneVisibility == IID_IExplorerPaneVisibility
const SID_EXPLORER_PANE_VISIBILITY: GUID = IExplorerPaneVisibility::IID;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ViewPreset {
    Details,
    LargeIcons,
    Tiles,
}

impl ViewPreset {
    pub fn next(self) -> Self {
        match self {
            ViewPreset::Details => ViewPreset::LargeIcons,
            ViewPreset::LargeIcons => ViewPreset::Tiles,
            ViewPreset::Tiles => ViewPreset::Details,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            ViewPreset::Details => "List",
            ViewPreset::LargeIcons => "Icons",
            ViewPreset::Tiles => "Tiles",
        }
    }
}

#[derive(Debug, Default)]
pub struct SharedNavInfo {
    pub title: String,
    pub path: String,
}

#[derive(Debug)]
pub struct PaneFlags {
    pub nav_pane: AtomicBool,
    pub details_pane: AtomicBool,
    pub preview_pane: AtomicBool,
}

impl PaneFlags {
    pub fn new() -> Self {
        Self {
            nav_pane: AtomicBool::new(true),
            details_pane: AtomicBool::new(false),
            preview_pane: AtomicBool::new(false),
        }
    }
}

#[implement(IServiceProvider, IExplorerPaneVisibility)]
struct BrowserSite {
    panes: Arc<PaneFlags>,
}

impl IServiceProvider_Impl for BrowserSite_Impl {
    fn QueryService(
        &self,
        guidservice: *const GUID,
        riid: *const GUID,
        ppvobject: *mut *mut c_void,
    ) -> windows::core::Result<()> {
        unsafe {
            if ppvobject.is_null() || guidservice.is_null() || riid.is_null() {
                return Err(E_NOINTERFACE.into());
            }
            *ppvobject = ptr::null_mut();
            if *guidservice == SID_EXPLORER_PANE_VISIBILITY
                && *riid == IExplorerPaneVisibility::IID
            {
                let iface: IExplorerPaneVisibility = self.cast()?;
                *ppvobject = iface.into_raw();
                return Ok(());
            }
            Err(E_NOINTERFACE.into())
        }
    }
}

impl IExplorerPaneVisibility_Impl for BrowserSite_Impl {
    fn GetPaneState(&self, ep: *const GUID) -> windows::core::Result<u32> {
        unsafe {
            if ep.is_null() {
                return Ok(EPS_DONTCARE.0 as u32);
            }
            let pane = *ep;
            let state = if pane == EP_NavPane {
                if self.panes.nav_pane.load(Ordering::Relaxed) {
                    (EPS_DEFAULT_ON.0 | EPS_FORCE.0) as u32
                } else {
                    (EPS_DEFAULT_OFF.0 | EPS_FORCE.0) as u32
                }
            } else if pane == EP_DetailsPane {
                if self.panes.details_pane.load(Ordering::Relaxed) {
                    (EPS_DEFAULT_ON.0 | EPS_FORCE.0) as u32
                } else {
                    (EPS_DEFAULT_OFF.0 | EPS_FORCE.0) as u32
                }
            } else if pane == EP_PreviewPane {
                if self.panes.preview_pane.load(Ordering::Relaxed) {
                    (EPS_DEFAULT_ON.0 | EPS_FORCE.0) as u32
                } else {
                    (EPS_DEFAULT_OFF.0 | EPS_FORCE.0) as u32
                }
            } else if pane == EP_Commands || pane == EP_QueryPane || pane == EP_AdvQueryPane {
                // Hide legacy Windows 7 command/query strip; our modern bar replaces it
                (EPS_DEFAULT_OFF.0 | EPS_FORCE.0) as u32
            } else if pane == EP_StatusBar {
                (EPS_DEFAULT_ON.0 | EPS_FORCE.0) as u32
            } else {
                EPS_DONTCARE.0 as u32
            };
            Ok(state)
        }
    }
}

#[implement(IExplorerBrowserEvents)]
struct BrowserEvents {
    tab_id: usize,
    main_hwnd: HWND,
    host_hwnd: HWND,
    dark_mode: Arc<AtomicBool>,
    nav_info: Arc<Mutex<SharedNavInfo>>,
}

impl IExplorerBrowserEvents_Impl for BrowserEvents_Impl {
    fn OnNavigationPending(&self, _pidlfolder: *const ITEMIDLIST) -> windows::core::Result<()> {
        Ok(())
    }

    fn OnViewCreated(&self, _psv: Option<&IShellView>) -> windows::core::Result<()> {
        apply_explorer_tree_theme(self.host_hwnd, self.dark_mode.load(Ordering::Relaxed));
        Ok(())
    }

    fn OnNavigationComplete(&self, pidlfolder: *const ITEMIDLIST) -> windows::core::Result<()> {
        if !pidlfolder.is_null() {
            let display = pidl_to_string(pidlfolder, SIGDN_NORMALDISPLAY)
                .unwrap_or_else(|| "Folder".to_string());
            let path = pidl_to_string(pidlfolder, SIGDN_FILESYSPATH)
                .or_else(|| pidl_to_string(pidlfolder, SIGDN_DESKTOPABSOLUTEPARSING))
                .unwrap_or_else(|| display.clone());

            if let Ok(mut guard) = self.nav_info.lock() {
                guard.title = display;
                guard.path = path;
            }
        }

        apply_explorer_tree_theme(self.host_hwnd, self.dark_mode.load(Ordering::Relaxed));
        unsafe {
            let _ = PostMessageW(self.main_hwnd, WM_APP_NAV_COMPLETE, WPARAM(self.tab_id), LPARAM(0));
        }
        Ok(())
    }

    fn OnNavigationFailed(&self, _pidlfolder: *const ITEMIDLIST) -> windows::core::Result<()> {
        Ok(())
    }
}

fn pidl_to_string(pidl: *const ITEMIDLIST, flags: windows::Win32::UI::Shell::SIGDN) -> Option<String> {
    unsafe {
        let pwstr = SHGetNameFromIDList(pidl, flags).ok()?;
        let s = pwstr.to_string().ok();
        CoTaskMemFree(Some(pwstr.0 as *const c_void));
        s
    }
}

pub struct ExplorerTab {
    pub id: usize,
    pub host_hwnd: HWND,
    pub browser: IExplorerBrowser,
    advise_cookie: u32,
    pub nav_info: Arc<Mutex<SharedNavInfo>>,
    pub panes: Arc<PaneFlags>,
    pub view_preset: ViewPreset,
}

impl ExplorerTab {
    pub fn create(
        id: usize,
        main_hwnd: HWND,
        rect: RECT,
        dark_mode: Arc<AtomicBool>,
        initial_path: Option<&str>,
    ) -> Result<Self, String> {
        unsafe {
            let class_w = wide_null("STATIC");
            let host_hwnd = CreateWindowExW(
                WINDOW_EX_STYLE(0),
                PCWSTR(class_w.as_ptr()),
                PCWSTR::null(),
                WS_CHILD | WS_CLIPCHILDREN | WS_CLIPSIBLINGS,
                rect.left,
                rect.top,
                (rect.right - rect.left).max(1),
                (rect.bottom - rect.top).max(1),
                main_hwnd,
                None,
                None,
                None,
            )
            .map_err(|e| format!("Failed to create tab host window: {}", e))?;

            // Allow/disallow dark mode on host BEFORE IExplorerBrowser::Initialize() creates UIItemsView!
            let is_dark = dark_mode.load(Ordering::Relaxed);
            allow_dark_mode_for_window(host_hwnd, is_dark);

            let browser: IExplorerBrowser =
                CoCreateInstance(&ExplorerBrowser, None, CLSCTX_INPROC_SERVER)
                    .map_err(|e| format!("CoCreateInstance(ExplorerBrowser) failed: {}", e))?;

            let panes = Arc::new(PaneFlags::new());
            if let Ok(with_site) = browser.cast::<IObjectWithSite>() {
                let site: IServiceProvider = BrowserSite {
                    panes: Arc::clone(&panes),
                }
                .into();
                let _ = with_site.SetSite(&site);
            }

            let _ = browser.SetOptions(EBO_SHOWFRAMES | EBO_ALWAYSNAVIGATE);

            let local_rect = RECT {
                left: 0,
                top: 0,
                right: (rect.right - rect.left).max(1),
                bottom: (rect.bottom - rect.top).max(1),
            };
            let fs = FOLDERSETTINGS {
                ViewMode: FVM_DETAILS.0 as u32,
                // FWF_SHOWSELALWAYS keeps clicked/selected apps & files clearly highlighted
                fFlags: FWF_SHOWSELALWAYS.0 as u32,
            };

            browser
                .Initialize(host_hwnd, &local_rect, Some(&fs))
                .map_err(|e| format!("IExplorerBrowser::Initialize failed: {}", e))?;

            let nav_info = Arc::new(Mutex::new(SharedNavInfo {
                title: "This PC".to_string(),
                path: String::new(),
            }));

            let events: IExplorerBrowserEvents = BrowserEvents {
                tab_id: id,
                main_hwnd,
                host_hwnd,
                dark_mode: Arc::clone(&dark_mode),
                nav_info: Arc::clone(&nav_info),
            }
            .into();
            let advise_cookie = browser.Advise(&events).unwrap_or(0);

            apply_explorer_tree_theme(host_hwnd, dark_mode.load(Ordering::Relaxed));

            let tab = Self {
                id,
                host_hwnd,
                browser,
                advise_cookie,
                nav_info,
                panes,
                view_preset: ViewPreset::Details,
            };

            if let Some(p) = initial_path {
                if !p.trim().is_empty() && tab.navigate_to_path(p).is_err() {
                    let _ = tab.navigate_computer();
                }
            } else {
                let _ = tab.navigate_computer();
            }

            Ok(tab)
        }
    }

    pub fn title(&self) -> String {
        self.nav_info
            .lock()
            .map(|g| {
                if g.title.is_empty() {
                    "This PC".to_string()
                } else {
                    g.title.clone()
                }
            })
            .unwrap_or_else(|_| "Folder".to_string())
    }

    pub fn current_path(&self) -> String {
        self.nav_info
            .lock()
            .map(|g| g.path.clone())
            .unwrap_or_default()
    }

    pub fn set_bounds(&self, rect: RECT) {
        let w = (rect.right - rect.left).max(1);
        let h = (rect.bottom - rect.top).max(1);
        unsafe {
            let _ = MoveWindow(self.host_hwnd, rect.left, rect.top, w, h, true);
            let local = RECT {
                left: 0,
                top: 0,
                right: w,
                bottom: h,
            };
            let _ = self.browser.SetRect(None, local);
        }
    }

    pub fn set_visible(&self, visible: bool) {
        unsafe {
            let _ = ShowWindow(self.host_hwnd, if visible { SW_SHOW } else { SW_HIDE });
        }
    }

    pub fn navigate_computer(&self) -> Result<(), String> {
        unsafe {
            let pidl = SHGetKnownFolderIDList(&FOLDERID_ComputerFolder, 0, None)
                .map_err(|e| format!("SHGetKnownFolderIDList failed: {}", e))?;
            let res = self.browser.BrowseToIDList(pidl, SBSP_ABSOLUTE);
            ILFree(Some(pidl as *const ITEMIDLIST));
            res.map_err(|e| format!("BrowseToIDList failed: {}", e))
        }
    }

    pub fn navigate_to_path(&self, raw_path: &str) -> Result<(), String> {
        let wide = wide_null(raw_path);
        unsafe {
            let mut pidl: *mut ITEMIDLIST = ptr::null_mut();
            let mut sfgao = 0u32;
            SHParseDisplayName(PCWSTR(wide.as_ptr()), None, &mut pidl, 0, Some(&mut sfgao))
                .map_err(|e| format!("Invalid path '{}': {}", raw_path, e))?;
            let res = self.browser.BrowseToIDList(pidl, SBSP_ABSOLUTE);
            ILFree(Some(pidl as *const ITEMIDLIST));
            res.map_err(|e| format!("Cannot browse '{}': {}", raw_path, e))
        }
    }

    /// Triggers native Windows Search inside `IExplorerBrowser` using `search-ms:`.
    pub fn navigate_search(&self, query: &str) -> Result<(), String> {
        let q = query.trim();
        if q.is_empty() {
            return Ok(());
        }
        let loc = self.current_path();
        let encoded_q = percent_encode(q);
        let uri = if !loc.is_empty() && std::path::Path::new(&loc).is_dir() {
            let encoded_loc = percent_encode(&loc);
            format!(
                "search-ms:displayname=Search%20Results&crumb=System.Generic.String%3A{}&crumb=location:{}",
                encoded_q, encoded_loc
            )
        } else {
            format!(
                "search-ms:displayname=Search%20Results&crumb=System.Generic.String%3A{}",
                encoded_q
            )
        };
        self.navigate_to_path(&uri)
    }

    pub fn go_back(&self) {
        unsafe {
            let _ = self.browser.BrowseToIDList(ptr::null(), SBSP_NAVIGATEBACK);
        }
    }

    pub fn go_forward(&self) {
        unsafe {
            let _ = self
                .browser
                .BrowseToIDList(ptr::null(), SBSP_NAVIGATEFORWARD);
        }
    }

    pub fn go_up(&self) {
        unsafe {
            let _ = self.browser.BrowseToIDList(ptr::null(), SBSP_PARENT);
        }
    }

    pub fn refresh(&self) {
        unsafe {
            if let Ok(view) = self.browser.GetCurrentView::<IShellView>() {
                let _ = view.Refresh();
            }
        }
    }

    pub fn cycle_view_mode(&mut self) {
        self.view_preset = self.view_preset.next();
        self.apply_view_preset();
    }

    pub fn apply_view_preset(&self) {
        unsafe {
            if let Ok(fv2) = self.browser.GetCurrentView::<IFolderView2>() {
                let (mode, size) = match self.view_preset {
                    ViewPreset::Details => (FVM_DETAILS, 16),
                    ViewPreset::LargeIcons => (FVM_ICON, 96),
                    ViewPreset::Tiles => (FVM_TILE, 48),
                };
                let _ = fv2.SetViewModeAndIconSize(mode, size);
            }
        }
    }

    /// Cleanly recreates this tab's `IExplorerBrowser` after a Dark/Light mode change
    /// so Windows' DirectUI `UIItemsView`, headers, scrollbars, and navigation tree
    /// initialize 100% cleanly in the new theme with zero half-themed glitches.
    pub fn recreate_for_theme(
        self,
        main_hwnd: HWND,
        rect: RECT,
        dark_mode: Arc<AtomicBool>,
        visible: bool,
    ) -> Result<Self, String> {
        let id = self.id;
        let path = self.current_path();
        let view_preset = self.view_preset;
        let show_nav = self.panes.nav_pane.load(Ordering::Relaxed);
        let show_details = self.panes.details_pane.load(Ordering::Relaxed);
        let show_preview = self.panes.preview_pane.load(Ordering::Relaxed);

        self.destroy();

        let path_opt = if path.is_empty() { None } else { Some(path.as_str()) };
        let mut rebuilt = Self::create(id, main_hwnd, rect, dark_mode, path_opt)?;
        rebuilt.panes.nav_pane.store(show_nav, Ordering::Relaxed);
        rebuilt.panes.details_pane.store(show_details, Ordering::Relaxed);
        rebuilt.panes.preview_pane.store(show_preview, Ordering::Relaxed);
        rebuilt.view_preset = view_preset;
        if show_details || show_preview || !show_nav {
            rebuilt.reapply_current_location();
        }
        rebuilt.apply_view_preset();
        rebuilt.set_visible(visible);
        if visible {
            rebuilt.focus_view();
        }
        Ok(rebuilt)
    }

    pub fn toggle_details_pane(&self) {
        let next = !self.panes.details_pane.load(Ordering::Relaxed);
        self.panes.details_pane.store(next, Ordering::Relaxed);
        if next {
            self.panes.preview_pane.store(false, Ordering::Relaxed);
        }
        self.reapply_current_location();
    }

    pub fn toggle_preview_pane(&self) {
        let next = !self.panes.preview_pane.load(Ordering::Relaxed);
        self.panes.preview_pane.store(next, Ordering::Relaxed);
        if next {
            self.panes.details_pane.store(false, Ordering::Relaxed);
        }
        self.reapply_current_location();
    }

    fn reapply_current_location(&self) {
        // Re-navigating refreshes IExplorerPaneVisibility layout cleanly
        let path = self.current_path();
        if !path.is_empty() && self.navigate_to_path(&path).is_ok() {
            return;
        }
        let _ = self.navigate_computer();
    }

    pub fn focus_view(&self) {
        unsafe {
            if let Ok(view) = self.browser.GetCurrentView::<IShellView>() {
                let _ = view.UIActivate(SVUIA_ACTIVATE_FOCUS.0 as u32);
            }
        }
    }

    pub fn destroy(self) {
        unsafe {
            if self.advise_cookie != 0 {
                let _ = self.browser.Unadvise(self.advise_cookie);
            }
            if let Ok(with_site) = self.browser.cast::<IObjectWithSite>() {
                let _ = with_site.SetSite(None);
            }
            let _ = self.browser.Destroy();
            let _ = DestroyWindow(self.host_hwnd);
        }
    }
}

fn percent_encode(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(b as char);
            }
            _ => {
                out.push_str(&format!("%{:02X}", b));
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn percent_encode_spaces_and_backslashes() {
        assert_eq!(percent_encode("C:\\My Photos"), "C%3A%5CMy%20Photos");
    }
}
