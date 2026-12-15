use crate::desktop::{Window, advance};
use std::{
    ops::Range,
    ptr::{null, null_mut},
};
use windows_sys::{
    Win32::{
        Foundation::*,
        Graphics::{Dwm::*, Gdi::*},
        System::Registry::*,
        UI::{Controls::*, Input::KeyboardAndMouse::*, WindowsAndMessaging::*},
    },
    core::w,
};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Hit {
    Card(usize),
    Close(usize),
}

pub struct Grid {
    work: RECT,
    pub bounds: RECT,
    pub cols: usize,
    count: usize,
    capacity: usize,
    first: usize,
    wheel_remainder: i32,
    header_height: i32,
    width: i32,
    height: i32,
    gap: i32,
    dpi: i32,
}

impl Grid {
    pub fn new(work: RECT, dpi: i32, count: usize, all_screens: bool) -> Self {
        let w = work.right - work.left;
        let h = work.bottom - work.top;
        let dpi = dpi.min(w * 96 / 340).min(h * 96 / 295).max(1);
        let px = |n| (n * dpi + 48) / 96;
        let gap = px(10);
        let header_height = if all_screens { px(32) } else { 0 };
        let available_w = w * 94 / 100 - 3 * gap;
        let available_h = h * 94 / 100 - 3 * gap - header_height;
        let mut preview_w = 480;
        let (width, height, max_cols, max_rows) = loop {
            let width = px(preview_w) + 2 * px(12);
            let height = px(preview_w * 9 / 16) + 2 * px(12) + px(28);
            let cols = (available_w / (width + gap)) as usize;
            let rows = (available_h / (height + gap)) as usize;
            if cols * rows >= count || preview_w == 160 {
                break (width, height, cols.max(1), rows.max(1));
            }
            preview_w -= 16;
        };
        let rows = count.div_ceil(max_cols).clamp(1, max_rows);
        let cols = count.div_ceil(rows).clamp(1, max_cols);
        let used_w = cols as i32 * (width + gap) + 3 * gap;
        let used_h = rows as i32 * (height + gap) + 3 * gap + header_height;
        let left = work.left + (w - used_w) / 2;
        let top = work.top + (h - used_h) / 2;
        let bounds = RECT { left, top, right: left + used_w, bottom: top + used_h };
        Self {
            work,
            bounds,
            cols,
            capacity: cols * rows,
            count,
            width,
            height,
            gap,
            dpi,
            first: 0,
            wheel_remainder: 0,
            header_height,
        }
    }

    fn px(&self, n: i32) -> i32 {
        (n * self.dpi + 48) / 96
    }

    pub fn page(&self) -> Range<usize> {
        self.first..(self.first + self.capacity).min(self.count)
    }

    pub fn reveal(&mut self, index: usize) {
        let row_start = index / self.cols * self.cols;
        if index < self.first {
            self.first = row_start;
        } else if index >= self.first + self.capacity {
            self.first = row_start + self.cols - self.capacity;
        }
    }

    pub fn scroll(&mut self, selected: usize, delta: i16) -> usize {
        self.wheel_remainder -= i32::from(delta);
        let ticks = self.wheel_remainder / WHEEL_DELTA as i32;
        self.wheel_remainder %= WHEEL_DELTA as i32;
        if self.count <= self.capacity {
            return advance(selected, self.count, ticks as isize);
        }
        let slot = selected - self.first;
        let last = (self.count - self.capacity).div_ceil(self.cols);
        let row = (self.first / self.cols).saturating_add_signed(ticks as isize).min(last);
        self.first = row * self.cols;
        (self.first + slot).min(self.count - 1)
    }

    pub fn card(&self, index: usize) -> RECT {
        let col = index % self.cols;
        let row = (index - self.first) / self.cols;
        let empty = self.cols - self.cols.min(self.count - (index - col));
        let left = self.gap * 2 + (2 * col + empty) as i32 * (self.width + self.gap) / 2;
        let top = self.gap * 2 + self.header_height + row as i32 * (self.height + self.gap);
        RECT { left, top, right: left + self.width, bottom: top + self.height }
    }

    pub fn resize(&mut self, count: usize, selected: usize) {
        let mut next = Self::new(self.work, self.dpi, count, self.header_height > 0);
        let last = count.saturating_sub(next.capacity).div_ceil(next.cols) * next.cols;
        next.first = self.first.min(last);
        next.reveal(selected);
        *self = next;
    }

    fn close_rect(&self, card: RECT) -> RECT {
        RECT {
            left: card.right - self.px(38),
            right: card.right - self.px(6),
            top: card.top + self.px(5),
            bottom: card.top + self.px(35),
        }
    }

    pub fn hit(&self, x: i32, y: i32) -> Option<Hit> {
        let inside = |r: RECT| x >= r.left && x < r.right && y >= r.top && y < r.bottom;
        self.page().find_map(|i| {
            let r = self.card(i);
            inside(r).then(|| if inside(self.close_rect(r)) { Hit::Close(i) } else { Hit::Card(i) })
        })
    }
}

struct Thumbnail(isize);

impl Drop for Thumbnail {
    fn drop(&mut self) {
        unsafe {
            DwmUnregisterThumbnail(self.0);
        }
    }
}

impl Thumbnail {
    fn new(panel: HWND, source: HWND) -> Option<Self> {
        unsafe {
            let mut id = 0;
            (DwmRegisterThumbnail(panel, source, &mut id) >= 0).then(|| Self(id))
        }
    }

    fn position(&self, rect: RECT) -> bool {
        unsafe {
            let mut size = SIZE::default();
            if DwmQueryThumbnailSourceSize(self.0, &mut size) < 0 || size.cx <= 0 || size.cy <= 0 {
                return false;
            }
            let (w, h) = (rect.right - rect.left, rect.bottom - rect.top);
            let scale = (w as f64 / size.cx as f64).min(h as f64 / size.cy as f64).min(1.0);
            let x = (w - (size.cx as f64 * scale).round() as i32) / 2;
            let y = (h - (size.cy as f64 * scale).round() as i32) / 2;
            let properties = DWM_THUMBNAIL_PROPERTIES {
                dwFlags: DWM_TNP_RECTDESTINATION | DWM_TNP_VISIBLE,
                rcDestination: inset(rect, x, y),
                fVisible: 1,
                ..Default::default()
            };
            DwmUpdateThumbnailProperties(self.0, &properties) >= 0
        }
    }
}

fn inset(r: RECT, x: i32, y: i32) -> RECT {
    RECT { left: r.left + x, top: r.top + y, right: r.right - x, bottom: r.bottom - y }
}

fn icon(hwnd: HWND) -> HICON {
    unsafe {
        let mut result = GetClassLongPtrW(hwnd, GCLP_HICONSM);
        if result == 0 {
            result = GetClassLongPtrW(hwnd, GCLP_HICON);
        }
        if result == 0 {
            SendMessageTimeoutW(
                hwnd,
                WM_GETICON,
                ICON_SMALL2 as _,
                0,
                SMTO_ABORTIFHUNG | SMTO_BLOCK,
                2,
                &mut result,
            );
        }
        if result == 0 { LoadIconW(null_mut(), IDI_APPLICATION) } else { result as HICON }
    }
}

fn light_theme() -> bool {
    let mut light = 0u32;
    unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            w!("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize"),
            w!("AppsUseLightTheme"),
            RRF_RT_REG_DWORD,
            null_mut(),
            (&raw mut light).cast(),
            &mut 4,
        );
    }
    light != 0
}

pub struct Panel {
    hover: Option<Hit>,
    pressed: Option<(u32, Hit)>,
    page: Range<usize>,
    previews: Vec<(HICON, Option<Thumbnail>)>,
    light: bool,
}

impl Panel {
    pub fn new() -> Self {
        Self { hover: None, pressed: None, page: 0..0, previews: Vec::new(), light: light_theme() }
    }

    pub fn pointer(&mut self, hwnd: HWND, msg: u32, hit: Option<Hit>) -> Option<Hit> {
        if self.hover != hit {
            unsafe {
                if self.hover.is_none() && hit.is_some() {
                    TrackMouseEvent(&mut TRACKMOUSEEVENT {
                        cbSize: size_of::<TRACKMOUSEEVENT>() as _,
                        dwFlags: TME_LEAVE,
                        hwndTrack: hwnd,
                        ..Default::default()
                    });
                }
                InvalidateRect(hwnd, null(), 0);
            }
            self.hover = hit;
        }
        let action = match (msg, hit) {
            (WM_MBUTTONDOWN | WM_MBUTTONUP, Some(Hit::Card(i))) => Some(Hit::Close(i)),
            _ => hit,
        };
        match msg {
            WM_LBUTTONDOWN => self.pressed = action.map(|a| (WM_LBUTTONUP, a)),
            WM_MBUTTONDOWN => self.pressed = action.map(|a| (WM_MBUTTONUP, a)),
            WM_LBUTTONUP | WM_MBUTTONUP => {
                let (up, start) = self.pressed.take()?;
                return action.filter(|&end| up == msg && start == end);
            }
            WM_MOUSELEAVE => self.pressed = None,
            _ => {}
        }
        None
    }

    pub fn refresh(&mut self, hwnd: HWND, grid: &Grid, windows: &[Window]) {
        let page = grid.page();
        if self.page != page {
            self.pressed = None;
            let mut shown = Vec::with_capacity(page.len());
            for i in page.clone() {
                let mut rect = inset(grid.card(i), grid.px(12), grid.px(12));
                rect.top += grid.px(28);
                let (app_icon, thumb) = if self.page.contains(&i) {
                    std::mem::take(&mut self.previews[i - self.page.start])
                } else {
                    let source = windows[i].hwnd;
                    (icon(source), Thumbnail::new(hwnd, source))
                };
                shown.push((app_icon, thumb.filter(|t| t.position(rect))));
            }
            self.previews = shown;
            self.page = page;
            unsafe {
                let mut pt = POINT::default();
                if GetCursorPos(&mut pt) != 0 && ScreenToClient(hwnd, &mut pt) != 0 {
                    self.pointer(hwnd, WM_MOUSEMOVE, grid.hit(pt.x, pt.y));
                }
            }
        }
        unsafe {
            InvalidateRect(hwnd, null(), 0);
        }
    }

    pub fn paint(&self, hwnd: HWND, grid: &Grid, windows: &[Window], selected: usize) {
        unsafe {
            let mut ps = PAINTSTRUCT::default();
            let dest = BeginPaint(hwnd, &mut ps);
            let mut rect = RECT::default();
            GetClientRect(hwnd, &mut rect);
            let mut dc = null_mut();
            let buffer = BeginBufferedPaint(dest, &rect, BPBF_COMPATIBLEBITMAP, null(), &mut dc);
            if buffer == 0 {
                dc = dest;
            }
            let saved = SaveDC(dc);
            let px = |n| grid.px(n);
            let font = CreateFontW(
                -px(14),
                0,
                0,
                0,
                FW_NORMAL as _,
                0,
                0,
                0,
                DEFAULT_CHARSET as _,
                0,
                0,
                CLEARTYPE_QUALITY as _,
                0,
                w!("Microsoft YaHei UI"),
            );
            SelectObject(dc, font);
            SelectObject(dc, GetStockObject(NULL_PEN));
            SelectObject(dc, GetStockObject(DC_BRUSH));
            SetBkMode(dc, TRANSPARENT as _);
            let [bg, card, focus, accent, title]: [u32; 5] = if self.light {
                [0xf5f5f5, 0xffffff, 0xe3f2fd, 0x2962ff, 0x1e1e2e]
            } else {
                [0x161b22, 0x21262d, 0x1c314f, 0x58a6ff, 0xe6edf3]
            };
            let color = |rgb: u32| rgb.swap_bytes() >> 8;
            let fill = |r: RECT, rgb, radius| {
                SetDCBrushColor(dc, color(rgb));
                RoundRect(dc, r.left, r.top, r.right + 1, r.bottom + 1, radius, radius);
            };
            SetTextColor(dc, color(title));
            let text = |s: &[u16], mut r: RECT| {
                DrawTextW(
                    dc,
                    s.as_ptr(),
                    s.len() as _,
                    &mut r,
                    DT_LEFT | DT_NOPREFIX | DT_VCENTER | DT_END_ELLIPSIS | DT_SINGLELINE,
                );
            };
            fill(rect, bg, 0);
            if grid.header_height > 0 {
                let mut header = inset(rect, 2 * grid.gap, 0);
                header.bottom = px(50);
                text(&"所有屏幕".encode_utf16().collect::<Vec<_>>(), header);
            }
            for (i, &(app_icon, ref thumb)) in self.page.clone().zip(&self.previews) {
                let r = grid.card(i);
                if i == selected {
                    fill(r, accent, px(20));
                    fill(inset(r, px(2), px(2)), focus, px(16));
                } else {
                    fill(r, card, px(20));
                }
                let mut label = inset(r, px(12), 0);
                label.bottom = r.top + px(40);
                DrawIconEx(
                    dc,
                    label.left,
                    r.top + px(11),
                    app_icon,
                    px(18),
                    px(18),
                    0,
                    null_mut(),
                    DI_NORMAL,
                );
                label.left += px(26);
                if matches!(self.hover, Some(Hit::Card(j) | Hit::Close(j)) if j == i) {
                    let button = grid.close_rect(r);
                    label.right = button.left - px(6);
                    let hot = self.hover == Some(Hit::Close(i));
                    let normal = if self.light { 0xe9edf2 } else { 0x363e49 };
                    fill(button, if hot { 0xc42b1c } else { normal }, px(10));
                    let x = (button.left + button.right) / 2;
                    let y = (button.top + button.bottom) / 2;
                    let d = px(5);
                    let pen = CreatePen(PS_SOLID, px(2), color(if hot { 0xffffff } else { title }));
                    let old = SelectObject(dc, pen);
                    for dy in [-d, d] {
                        MoveToEx(dc, x - d, y - dy, null_mut());
                        LineTo(dc, x + d, y + dy);
                    }
                    SelectObject(dc, old);
                    DeleteObject(pen);
                }
                text(&windows[i].title, label);
                if thumb.is_none() {
                    DrawIconEx(
                        dc,
                        (r.left + r.right) / 2 - px(16),
                        (r.top + r.bottom) / 2,
                        app_icon,
                        px(32),
                        px(32),
                        0,
                        null_mut(),
                        DI_NORMAL,
                    );
                }
            }
            RestoreDC(dc, saved);
            DeleteObject(font);
            if buffer != 0 {
                EndBufferedPaint(buffer, 1);
            }
            EndPaint(hwnd, &ps);
        }
    }
}
