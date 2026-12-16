use crate::browser::ViewPreset;
use crate::integration::wide_null;
use crate::theme::{rgb, Palette};
use windows::Win32::Foundation::{COLORREF, POINT, RECT};
use windows::Win32::Graphics::Gdi::{
    BitBlt, CreateCompatibleBitmap, CreateCompatibleDC, CreateFontW, CreatePen, CreateSolidBrush,
    DeleteDC, DeleteObject, DrawTextW, FillRect, LineTo, MoveToEx, RoundRect, SelectObject,
    SetBkMode, SetTextColor, CLEARTYPE_QUALITY, CLIP_DEFAULT_PRECIS, DEFAULT_CHARSET,
    DEFAULT_PITCH, DT_CENTER, DT_END_ELLIPSIS, DT_LEFT, DT_SINGLELINE, DT_VCENTER, FF_DONTCARE,
    FW_NORMAL, FW_SEMIBOLD, HDC, HFONT, OUT_DEFAULT_PRECIS, PS_SOLID, SRCCOPY, TRANSPARENT,
};

pub fn scale_px(px: i32, dpi: u32) -> i32 {
    (((px as i64 * dpi as i64) + 48) / 96) as i32
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HitTarget {
    None,
    CaptionDrag,
    Tab(usize),
    TabClose(usize),
    NewTab,
    ThemeToggle,
    Minimize,
    Maximize,
    Close,
    Back,
    Forward,
    Up,
    Refresh,
    ViewCycle,
    DetailsToggle,
    PreviewToggle,
    Terminal,
    ShellIntegrate,
}

#[derive(Debug, Clone)]
pub struct TabVisual {
    pub title: String,
    pub active: bool,
}

#[derive(Debug, Clone)]
pub struct ChromeLayout {
    pub tab_strip_h: i32,
    pub total_top_h: i32,
    pub addr_frame: RECT,
    pub addr_edit: RECT,
    pub search_frame: RECT,
    pub search_edit: RECT,
    pub browser_rect: RECT,
    pub buttons: Vec<(HitTarget, RECT)>,
    pub tab_rects: Vec<(usize, RECT, Option<RECT>)>,
}

impl ChromeLayout {
    pub fn compute(
        client_w: i32,
        client_h: i32,
        dpi: u32,
        tab_count: usize,
        is_maximized: bool,
    ) -> Self {
        let s = |v: i32| scale_px(v, dpi);
        let top_pad = if is_maximized { s(2) } else { s(5) };
        let tab_strip_h = top_pad + s(34);
        let nav_bar_h = s(42);
        let total_top_h = tab_strip_h + nav_bar_h;

        let mut buttons = Vec::new();
        let mut tab_rects = Vec::new();

        // --- Row 1: Window caption buttons (right-aligned) ---
        let cap_w = s(46);
        let cap_h = tab_strip_h;
        let close_r = RECT {
            left: client_w - cap_w,
            top: 0,
            right: client_w,
            bottom: cap_h,
        };
        let max_r = RECT {
            left: close_r.left - cap_w,
            top: 0,
            right: close_r.left,
            bottom: cap_h,
        };
        let min_r = RECT {
            left: max_r.left - cap_w,
            top: 0,
            right: max_r.left,
            bottom: cap_h,
        };
        let theme_w = s(52);
        let theme_r = RECT {
            left: min_r.left - theme_w - s(6),
            top: top_pad + s(2),
            right: min_r.left - s(6),
            bottom: tab_strip_h - s(4),
        };

        buttons.push((HitTarget::Close, close_r));
        buttons.push((HitTarget::Maximize, max_r));
        buttons.push((HitTarget::Minimize, min_r));
        buttons.push((HitTarget::ThemeToggle, theme_r));

        // --- Row 1: Tabs (left-aligned) ---
        let left_margin = s(8);
        let plus_w = s(30);
        let drag_reserve = s(48);
        let avail_for_tabs = (theme_r.left - left_margin - plus_w - drag_reserve).max(s(90));
        let count = tab_count.max(1) as i32;
        let tab_gap = s(4);
        let tab_w = s(210).min(((avail_for_tabs - tab_gap * (count - 1)) / count).max(s(92)));

        let mut tx = left_margin;
        for idx in 0..tab_count {
            let r = RECT {
                left: tx,
                top: top_pad,
                right: tx + tab_w,
                bottom: tab_strip_h,
            };
            let close_btn = if tab_count > 1 {
                let sz = s(18);
                let cy = (r.top + r.bottom) / 2;
                Some(RECT {
                    left: r.right - sz - s(6),
                    top: cy - sz / 2,
                    right: r.right - s(6),
                    bottom: cy + sz / 2,
                })
            } else {
                None
            };
            tab_rects.push((idx, r, close_btn));
            tx += tab_w + tab_gap;
        }

        let new_tab_r = RECT {
            left: tx + s(2),
            top: top_pad + s(3),
            right: tx + s(2) + plus_w,
            bottom: tab_strip_h - s(4),
        };
        buttons.push((HitTarget::NewTab, new_tab_r));

        // --- Row 2: Navigation Bar ---
        let nav_top = tab_strip_h;
        let btn_h = s(28);
        let btn_y0 = nav_top + (nav_bar_h - btn_h) / 2;
        let btn_y1 = btn_y0 + btn_h;
        let nav_btn_w = s(30);
        let gap = s(4);

        let mut nx = s(8);
        for target in [
            HitTarget::Back,
            HitTarget::Forward,
            HitTarget::Up,
            HitTarget::Refresh,
        ] {
            buttons.push((
                target,
                RECT {
                    left: nx,
                    top: btn_y0,
                    right: nx + nav_btn_w,
                    bottom: btn_y1,
                },
            ));
            nx += nav_btn_w + gap;
        }
        nx += s(4);

        // Right-side action pills on Row 2
        let mut rx = client_w - s(8);
        let right_actions: [(HitTarget, i32); 5] = [
            (HitTarget::ShellIntegrate, s(62)),
            (HitTarget::Terminal, s(68)),
            (HitTarget::PreviewToggle, s(64)),
            (HitTarget::DetailsToggle, s(58)),
            (HitTarget::ViewCycle, s(64)),
        ];
        for (target, w) in right_actions {
            let r = RECT {
                left: rx - w,
                top: btn_y0,
                right: rx,
                bottom: btn_y1,
            };
            buttons.push((target, r));
            rx = r.left - gap;
        }
        rx -= s(4);

        // Search box & Address bar split the remaining horizontal space
        let remaining = (rx - nx).max(s(160));
        let search_w = if remaining > s(360) {
            (remaining * 30 / 100).clamp(s(150), s(240))
        } else {
            s(120)
        };
        let search_frame = RECT {
            left: rx - search_w,
            top: btn_y0,
            right: rx,
            bottom: btn_y1,
        };
        let addr_frame = RECT {
            left: nx,
            top: btn_y0,
            right: (search_frame.left - s(8)).max(nx + s(80)),
            bottom: btn_y1,
        };

        let pad_x = s(8);
        let pad_y = s(5);
        let addr_edit = RECT {
            left: addr_frame.left + pad_x,
            top: addr_frame.top + pad_y,
            right: (addr_frame.right - pad_x).max(addr_frame.left + pad_x + 4),
            bottom: (addr_frame.bottom - pad_y).max(addr_frame.top + pad_y + 4),
        };
        let search_edit = RECT {
            left: search_frame.left + pad_x,
            top: search_frame.top + pad_y,
            right: (search_frame.right - pad_x).max(search_frame.left + pad_x + 4),
            bottom: (search_frame.bottom - pad_y).max(search_frame.top + pad_y + 4),
        };

        let browser_rect = RECT {
            left: 0,
            top: total_top_h,
            right: client_w.max(1),
            bottom: client_h.max(total_top_h + 1),
        };

        Self {
            tab_strip_h,
            total_top_h,
            addr_frame,
            addr_edit,
            search_frame,
            search_edit,
            browser_rect,
            buttons,
            tab_rects,
        }
    }

    pub fn hit_test(&self, pt: POINT) -> HitTarget {
        for &(idx, r, close_opt) in &self.tab_rects {
            if let Some(cr) = close_opt {
                if pt_in_rect(pt, cr) {
                    return HitTarget::TabClose(idx);
                }
            }
            if pt_in_rect(pt, r) {
                return HitTarget::Tab(idx);
            }
        }
        for &(target, r) in &self.buttons {
            if pt_in_rect(pt, r) {
                return target;
            }
        }
        if pt.y >= 0 && pt.y < self.tab_strip_h {
            return HitTarget::CaptionDrag;
        }
        HitTarget::None
    }
}

pub fn pt_in_rect(pt: POINT, r: RECT) -> bool {
    pt.x >= r.left && pt.x < r.right && pt.y >= r.top && pt.y < r.bottom
}

pub struct ChromePaintState<'a> {
    pub layout: &'a ChromeLayout,
    pub tabs: &'a [TabVisual],
    pub hover: HitTarget,
    pub palette: &'a Palette,
    pub dpi: u32,
    pub is_maximized: bool,
    pub view_preset: ViewPreset,
    pub details_active: bool,
    pub preview_active: bool,
    pub shell_integrated: bool,
}

/// Paints the top frameless Windows 11 chrome using a flicker-free GDI backbuffer.
pub fn paint_chrome(hdc: HDC, client_w: i32, state: &ChromePaintState<'_>) {
    let h = state.layout.total_top_h;
    if client_w <= 0 || h <= 0 {
        return;
    }

    unsafe {
        let mem_dc = CreateCompatibleDC(hdc);
        let bmp = CreateCompatibleBitmap(hdc, client_w, h);
        let old_bmp = SelectObject(mem_dc, bmp);

        let p = state.palette;
        let dpi = state.dpi;
        let s = |v: i32| scale_px(v, dpi);

        // Background: Row 1 (Tab Strip) & Row 2 (Nav Bar)
        fill_rect(
            mem_dc,
            RECT {
                left: 0,
                top: 0,
                right: client_w,
                bottom: state.layout.tab_strip_h,
            },
            p.tab_strip_bg,
        );
        fill_rect(
            mem_dc,
            RECT {
                left: 0,
                top: state.layout.tab_strip_h,
                right: client_w,
                bottom: h,
            },
            p.bar_bg,
        );

        // Subtle divider between chrome and IExplorerBrowser
        draw_line(mem_dc, 0, h - 1, client_w, h - 1, p.divider, 1);

        let font_regular = create_ui_font(dpi, 13, false);
        let font_small = create_ui_font(dpi, 12, false);
        let old_font = SelectObject(mem_dc, font_regular);
        SetBkMode(mem_dc, TRANSPARENT);

        // --- Paint Tabs ---
        for &(idx, r, close_opt) in &state.layout.tab_rects {
            let Some(tab) = state.tabs.get(idx) else {
                continue;
            };
            let hovered = state.hover == HitTarget::Tab(idx) || state.hover == HitTarget::TabClose(idx);
            if tab.active {
                fill_round_rect(mem_dc, r, s(7), p.bar_bg, p.border);
                // Seamless merge into nav bar below
                fill_rect(
                    mem_dc,
                    RECT {
                        left: r.left + 1,
                        top: r.bottom - s(6),
                        right: r.right - 1,
                        bottom: r.bottom + 1,
                    },
                    p.bar_bg,
                );
            } else if hovered {
                let hr = RECT {
                    left: r.left,
                    top: r.top + s(1),
                    right: r.right,
                    bottom: r.bottom - s(3),
                };
                fill_round_rect(mem_dc, hr, s(6), p.hover_bg, p.hover_bg);
            }

            // Tiny yellow folder icon
            let cy = (r.top + r.bottom) / 2;
            let fx = r.left + s(10);
            draw_folder_mini(mem_dc, fx, cy - s(6), s(14), s(12), p.folder_yellow);

            // Title text
            let text_right = close_opt.map(|c| c.left - s(4)).unwrap_or(r.right - s(8));
            let mut tr = RECT {
                left: fx + s(20),
                top: r.top,
                right: text_right.max(fx + s(24)),
                bottom: r.bottom,
            };
            SetTextColor(
                mem_dc,
                if tab.active {
                    p.text_primary
                } else {
                    p.text_secondary
                },
            );
            let mut wide = wide_null(&tab.title);
            let tlen = wide.len().saturating_sub(1);
            DrawTextW(
                mem_dc,
                &mut wide[..tlen],
                &mut tr,
                DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS,
            );

            // Close 'x' button inside tab
            if let Some(cr) = close_opt {
                let close_hov = state.hover == HitTarget::TabClose(idx);
                if close_hov {
                    fill_round_rect(mem_dc, cr, s(4), p.active_bg, p.active_bg);
                }
                let cx = (cr.left + cr.right) / 2;
                let cy = (cr.top + cr.bottom) / 2;
                let d = s(3);
                let col = if close_hov { p.text_primary } else { p.text_muted };
                draw_line(mem_dc, cx - d, cy - d, cx + d, cy + d, col, 1);
                draw_line(mem_dc, cx + d, cy - d, cx - d, cy + d, col, 1);
            }
        }

        // --- Paint Input Frames (Address Bar & Search Box) ---
        fill_round_rect(mem_dc, state.layout.addr_frame, s(6), p.input_bg, p.border);
        fill_round_rect(mem_dc, state.layout.search_frame, s(6), p.input_bg, p.border);

        // --- Paint Buttons ---
        for &(target, r) in &state.layout.buttons {
            let hov = state.hover == target;
            match target {
                HitTarget::Close => {
                    if hov {
                        fill_rect(mem_dc, r, p.close_hover);
                    }
                    let col = if hov { rgb(255, 255, 255) } else { p.text_secondary };
                    let cx = (r.left + r.right) / 2;
                    let cy = (r.top + r.bottom) / 2;
                    let d = s(4);
                    draw_line(mem_dc, cx - d, cy - d, cx + d, cy + d, col, 1);
                    draw_line(mem_dc, cx + d, cy - d, cx - d, cy + d, col, 1);
                }
                HitTarget::Maximize => {
                    if hov {
                        fill_rect(mem_dc, r, p.hover_bg);
                    }
                    let col = if hov { p.text_primary } else { p.text_secondary };
                    let cx = (r.left + r.right) / 2;
                    let cy = (r.top + r.bottom) / 2;
                    let d = s(4);
                    if state.is_maximized {
                        stroke_rect(mem_dc, cx - d, cy - d + s(2), cx + d - s(2), cy + d, col);
                        draw_line(mem_dc, cx - d + s(2), cy - d, cx + d, cy - d, col, 1);
                        draw_line(mem_dc, cx + d, cy - d, cx + d, cy + d - s(2), col, 1);
                    } else {
                        stroke_rect(mem_dc, cx - d, cy - d, cx + d, cy + d, col);
                    }
                }
                HitTarget::Minimize => {
                    if hov {
                        fill_rect(mem_dc, r, p.hover_bg);
                    }
                    let col = if hov { p.text_primary } else { p.text_secondary };
                    let cx = (r.left + r.right) / 2;
                    let cy = (r.top + r.bottom) / 2;
                    let d = s(5);
                    draw_line(mem_dc, cx - d, cy, cx + d, cy, col, 1);
                }
                HitTarget::NewTab => {
                    if hov {
                        fill_round_rect(mem_dc, r, s(5), p.hover_bg, p.hover_bg);
                    }
                    let col = if hov { p.text_primary } else { p.text_secondary };
                    let cx = (r.left + r.right) / 2;
                    let cy = (r.top + r.bottom) / 2;
                    let d = s(5);
                    draw_line(mem_dc, cx - d, cy, cx + d, cy, col, 1);
                    draw_line(mem_dc, cx, cy - d, cx, cy + d, col, 1);
                }
                HitTarget::ThemeToggle => {
                    let lbl = if p.dark { "Light" } else { "Dark" };
                    paint_pill_btn(mem_dc, r, s(5), hov, false, lbl, p, font_small);
                }
                HitTarget::Back => {
                    if hov {
                        fill_round_rect(mem_dc, r, s(5), p.hover_bg, p.hover_bg);
                    }
                    let col = if hov { p.text_primary } else { p.text_secondary };
                    let cx = (r.left + r.right) / 2;
                    let cy = (r.top + r.bottom) / 2;
                    let d = s(5);
                    draw_line(mem_dc, cx + d, cy, cx - d, cy, col, 1);
                    draw_line(mem_dc, cx - d, cy, cx - s(1), cy - s(4), col, 1);
                    draw_line(mem_dc, cx - d, cy, cx - s(1), cy + s(4), col, 1);
                }
                HitTarget::Forward => {
                    if hov {
                        fill_round_rect(mem_dc, r, s(5), p.hover_bg, p.hover_bg);
                    }
                    let col = if hov { p.text_primary } else { p.text_secondary };
                    let cx = (r.left + r.right) / 2;
                    let cy = (r.top + r.bottom) / 2;
                    let d = s(5);
                    draw_line(mem_dc, cx - d, cy, cx + d, cy, col, 1);
                    draw_line(mem_dc, cx + d, cy, cx + s(1), cy - s(4), col, 1);
                    draw_line(mem_dc, cx + d, cy, cx + s(1), cy + s(4), col, 1);
                }
                HitTarget::Up => {
                    if hov {
                        fill_round_rect(mem_dc, r, s(5), p.hover_bg, p.hover_bg);
                    }
                    let col = if hov { p.text_primary } else { p.text_secondary };
                    let cx = (r.left + r.right) / 2;
                    let cy = (r.top + r.bottom) / 2;
                    let d = s(5);
                    draw_line(mem_dc, cx, cy + d, cx, cy - d, col, 1);
                    draw_line(mem_dc, cx, cy - d, cx - s(4), cy - s(1), col, 1);
                    draw_line(mem_dc, cx, cy - d, cx + s(4), cy - s(1), col, 1);
                }
                HitTarget::Refresh => {
                    if hov {
                        fill_round_rect(mem_dc, r, s(5), p.hover_bg, p.hover_bg);
                    }
                    let col = if hov { p.text_primary } else { p.text_secondary };
                    let cx = (r.left + r.right) / 2;
                    let cy = (r.top + r.bottom) / 2;
                    let d = s(5);
                    // Clean circular-ish refresh loop with arrowhead
                    draw_line(mem_dc, cx - d, cy - s(2), cx - s(2), cy - d, col, 1);
                    draw_line(mem_dc, cx - s(2), cy - d, cx + s(2), cy - d, col, 1);
                    draw_line(mem_dc, cx + s(2), cy - d, cx + d, cy - s(2), col, 1);
                    draw_line(mem_dc, cx - d, cy - s(2), cx - d, cy + s(2), col, 1);
                    draw_line(mem_dc, cx - d, cy + s(2), cx - s(2), cy + d, col, 1);
                    draw_line(mem_dc, cx - s(2), cy + d, cx + s(2), cy + d, col, 1);
                    draw_line(mem_dc, cx + s(2), cy + d, cx + d, cy + s(2), col, 1);
                    // Arrowhead at top-right
                    draw_line(mem_dc, cx + d, cy - s(2), cx + d, cy - d, col, 1);
                    draw_line(mem_dc, cx + d, cy - s(2), cx + s(1), cy - s(2), col, 1);
                }
                HitTarget::ViewCycle => {
                    paint_pill_btn(mem_dc, r, s(5), hov, false, state.view_preset.label(), p, font_small);
                }
                HitTarget::DetailsToggle => {
                    paint_pill_btn(mem_dc, r, s(5), hov, state.details_active, "Details", p, font_small);
                }
                HitTarget::PreviewToggle => {
                    paint_pill_btn(mem_dc, r, s(5), hov, state.preview_active, "Preview", p, font_small);
                }
                HitTarget::Terminal => {
                    paint_pill_btn(mem_dc, r, s(5), hov, false, "Terminal", p, font_small);
                }
                HitTarget::ShellIntegrate => {
                    let lbl = if state.shell_integrated { "Shell ✓" } else { "Shell +" };
                    paint_pill_btn(mem_dc, r, s(5), hov, state.shell_integrated, lbl, p, font_small);
                }
                _ => {}
            }
        }

        let _ = BitBlt(hdc, 0, 0, client_w, h, mem_dc, 0, 0, SRCCOPY);

        SelectObject(mem_dc, old_font);
        SelectObject(mem_dc, old_bmp);
        let _ = DeleteObject(font_regular);
        let _ = DeleteObject(font_small);
        let _ = DeleteObject(bmp);
        let _ = DeleteDC(mem_dc);
    }
}

unsafe fn paint_pill_btn(
    hdc: HDC,
    r: RECT,
    radius: i32,
    hovered: bool,
    active: bool,
    label: &str,
    p: &Palette,
    font: HFONT,
) {
    if active {
        fill_round_rect(hdc, r, radius, p.active_bg, p.border);
    } else if hovered {
        fill_round_rect(hdc, r, radius, p.hover_bg, p.border);
    }
    let prev = SelectObject(hdc, font);
    SetTextColor(
        hdc,
        if active || hovered {
            p.text_primary
        } else {
            p.text_secondary
        },
    );
    draw_centered_text(hdc, r, label);
    SelectObject(hdc, prev);
}

unsafe fn draw_centered_text(hdc: HDC, mut r: RECT, text: &str) {
    let mut wide = wide_null(text);
    let tlen = wide.len().saturating_sub(1);
    DrawTextW(
        hdc,
        &mut wide[..tlen],
        &mut r,
        DT_CENTER | DT_VCENTER | DT_SINGLELINE,
    );
}

unsafe fn fill_rect(hdc: HDC, r: RECT, col: COLORREF) {
    let brush = CreateSolidBrush(col);
    FillRect(hdc, &r, brush);
    let _ = DeleteObject(brush);
}

unsafe fn fill_round_rect(hdc: HDC, r: RECT, radius: i32, fill: COLORREF, stroke: COLORREF) {
    let brush = CreateSolidBrush(fill);
    let pen = CreatePen(PS_SOLID, 1, stroke);
    let old_b = SelectObject(hdc, brush);
    let old_p = SelectObject(hdc, pen);
    let _ = RoundRect(hdc, r.left, r.top, r.right, r.bottom, radius * 2, radius * 2);
    SelectObject(hdc, old_b);
    SelectObject(hdc, old_p);
    let _ = DeleteObject(brush);
    let _ = DeleteObject(pen);
}

unsafe fn draw_line(hdc: HDC, x0: i32, y0: i32, x1: i32, y1: i32, col: COLORREF, width: i32) {
    let pen = CreatePen(PS_SOLID, width, col);
    let old = SelectObject(hdc, pen);
    let _ = MoveToEx(hdc, x0, y0, None);
    let _ = LineTo(hdc, x1, y1);
    SelectObject(hdc, old);
    let _ = DeleteObject(pen);
}

unsafe fn stroke_rect(hdc: HDC, l: i32, t: i32, r: i32, b: i32, col: COLORREF) {
    draw_line(hdc, l, t, r, t, col, 1);
    draw_line(hdc, r, t, r, b, col, 1);
    draw_line(hdc, r, b, l, b, col, 1);
    draw_line(hdc, l, b, l, t, col, 1);
}

unsafe fn draw_folder_mini(hdc: HDC, x: i32, y: i32, w: i32, h: i32, col: COLORREF) {
    let tab = RECT {
        left: x,
        top: y,
        right: x + (w * 45 / 100),
        bottom: y + (h * 35 / 100),
    };
    let body = RECT {
        left: x,
        top: y + (h * 22 / 100),
        right: x + w,
        bottom: y + h,
    };
    fill_rect(hdc, tab, col);
    fill_round_rect(hdc, body, 2, col, col);
}

pub unsafe fn create_ui_font(dpi: u32, px: i32, bold: bool) -> HFONT {
    let h = -scale_px(px, dpi);
    let mut face = [0u16; 32];
    for (dst, src) in face.iter_mut().zip("Segoe UI".encode_utf16()) {
        *dst = src;
    }
    CreateFontW(
        h,
        0,
        0,
        0,
        if bold { FW_SEMIBOLD.0 as i32 } else { FW_NORMAL.0 as i32 },
        0,
        0,
        0,
        DEFAULT_CHARSET.0 as u32,
        OUT_DEFAULT_PRECIS.0 as u32,
        CLIP_DEFAULT_PRECIS.0 as u32,
        CLEARTYPE_QUALITY.0 as u32,
        (DEFAULT_PITCH.0 | FF_DONTCARE.0) as u32,
        windows::core::PCWSTR(face.as_ptr()),
    )
}
