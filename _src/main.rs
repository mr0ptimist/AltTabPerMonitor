#![windows_subsystem = "windows"]

#[cfg(test)]
#[path = "../_tests/behavior.rs"]
mod behavior;
mod desktop;
mod input;
mod panel;
mod tray;
#[cfg(test)]
#[path = "../_tests/windows.rs"]
mod windows;

use desktop::{Profile, Window, advance, start_index};
use input::Input;
use panel::{Grid, Hit, Panel};
use std::{
    io,
    os::windows::ffi::OsStrExt,
    ptr::{null, null_mut},
    sync::OnceLock,
};
use windows_sys::{
    Win32::{
        Foundation::*,
        Graphics::{Dwm::*, Gdi::*},
        System::{LibraryLoader::GetModuleHandleW, Threading::CreateMutexW},
        UI::{
            Controls::{BufferedPaintInit, BufferedPaintUnInit, WM_MOUSELEAVE},
            HiDpi::*,
            Input::KeyboardAndMouse::*,
            Shell::{
                IsUserAnAdmin, SEE_MASK_FLAG_NO_UI, SEE_MASK_NOASYNC, SHELLEXECUTEINFOW, ShellExecuteExW,
            },
            WindowsAndMessaging::*,
        },
    },
    core::{PCWSTR, w},
};

const WINDOW_CLASS: PCWSTR = w!("ToolsPlay.AltTabPerMonitor");
const MENU: u32 = WM_APP + 5;
const READD: u32 = WM_APP + 6;
static TASKBAR_CREATED: OnceLock<u32> = OnceLock::new();

struct Session {
    original: HWND,
    profile: Profile,
    display: HMONITOR,
    filter: Option<HMONITOR>,
    windows: Vec<Window>,
    grid: Grid,
    selected: usize,
    preview: Option<Panel>,
}

impl Session {
    fn begin(profile: Profile, display: HMONITOR, filter: Option<HMONITOR>, reverse: bool) -> Option<Self> {
        let original = unsafe { GetForegroundWindow() };
        let windows = Window::list(filter, original);
        let local = windows.first().is_some_and(|w| w.hwnd == original);
        let selected = start_index(windows.len(), local, reverse).unwrap_or_default();
        let grid = Self::layout(display, windows.len(), filter.is_none())?;
        Some(Self { original, profile, display, filter, windows, grid, selected, preview: None })
    }

    fn layout(display: HMONITOR, count: usize, all_screens: bool) -> Option<Grid> {
        let work = desktop::work_area(display)?;
        let (mut dpi, mut dy) = (96, 96);
        unsafe {
            GetDpiForMonitor(display, MDT_EFFECTIVE_DPI, &mut dpi, &mut dy);
        }
        Some(Grid::new(work, dpi as i32, count, all_screens))
    }

    fn follow_cursor(&mut self, hwnd: HWND, cursor: POINT) {
        let (display, filter) = self.profile.targets_at(cursor);
        if self.filter != filter {
            let Some(next) = Self::begin(self.profile, display, filter, false) else { return };
            if next.original != self.original {
                return;
            }
            *self = next;
        } else if self.display != display {
            let Some(grid) = Self::layout(display, self.windows.len(), filter.is_none()) else { return };
            self.display = display;
            self.grid = grid;
        } else {
            return;
        }
        self.show(hwnd);
    }

    fn step(&mut self, hwnd: HWND, delta: isize) {
        if self.windows.is_empty() {
            return;
        }
        self.selected = advance(self.selected, self.windows.len(), delta);
        if let Some(panel) = &mut self.preview {
            self.grid.reveal(self.selected);
            panel.refresh(hwnd, &self.grid, &self.windows);
        }
    }

    fn scroll(&mut self, hwnd: HWND, delta: i16) {
        if let Some(panel) = &mut self.preview {
            let next = self.grid.scroll(self.selected, delta);
            if self.selected != next {
                self.selected = next;
                panel.refresh(hwnd, &self.grid, &self.windows);
            }
        }
    }

    fn pointer(&mut self, hwnd: HWND, msg: u32, x: i32, y: i32) -> bool {
        let Some(panel) = &mut self.preview else { return false };
        let hit = if msg == WM_MOUSELEAVE { None } else { self.grid.hit(x, y) };
        match panel.pointer(hwnd, msg, hit) {
            Some(Hit::Card(i)) => {
                self.selected = i;
                return true;
            }
            Some(Hit::Close(i)) => self.windows[i].request_close(self.filter),
            None => {}
        }
        false
    }

    fn refresh_closed(&mut self, hwnd: HWND, foreground: HWND) -> bool {
        let count = self.windows.len();
        let mut original_closed = false;
        for i in (0..count).rev() {
            if self.windows[i].closed() {
                original_closed |= self.windows.remove(i).hwnd == self.original;
                if i < self.selected {
                    self.selected -= 1;
                }
            }
        }
        if count > 0 && self.windows.is_empty() {
            return false;
        }
        if original_closed && self.windows.iter().any(|w| w.hwnd == foreground) {
            self.original = foreground;
        }
        if foreground != self.original {
            return false;
        }
        if self.windows.len() != count {
            self.selected = self.selected.min(self.windows.len() - 1);
            self.grid.resize(self.windows.len(), self.selected);
            self.show(hwnd);
        }
        true
    }

    fn show(&mut self, hwnd: HWND) {
        if self.windows.is_empty() {
            unsafe { ShowWindow(hwnd, SW_HIDE) };
            return;
        }
        let r = self.grid.bounds;
        let mut preview = Panel::new();
        unsafe {
            SetWindowPos(
                hwnd,
                HWND_TOPMOST,
                r.left,
                r.top,
                r.right - r.left,
                r.bottom - r.top,
                SWP_NOACTIVATE,
            );
            self.grid.reveal(self.selected);
            preview.refresh(hwnd, &self.grid, &self.windows);
            self.preview = Some(preview);
            ShowWindow(hwnd, SW_SHOWNOACTIVATE);
            InvalidateRect(hwnd, null(), 0);
        }
    }
}

fn tab(hwnd: HWND, session: &mut Option<Session>, profile: Profile, cursor: POINT, delta: isize) {
    let profile = session.as_ref().map_or(profile, |s| s.profile);
    let (display, filter) = profile.targets_at(cursor);
    if let Some(s) = session
        && (s.display, s.filter) == (display, filter)
    {
        s.step(hwnd, delta);
        return;
    }
    let visible = session.as_ref().is_some_and(|s| s.preview.is_some());
    let Some(next) = Session::begin(profile, display, filter, delta < 0) else {
        finish(hwnd, session, false);
        return;
    };
    let s = session.insert(next);
    if visible {
        s.show(hwnd);
    } else {
        unsafe { SetTimer(hwnd, 1, 100, None) };
    }
}

fn finish(hwnd: HWND, session: &mut Option<Session>, commit: bool) {
    if let Some(s) = session.take() {
        unsafe {
            KillTimer(hwnd, 1);
            ShowWindow(hwnd, SW_HIDE);
            if commit
                && GetForegroundWindow() == s.original
                && let Some(window) = s.windows.get(s.selected)
            {
                window.activate(s.filter);
            }
        }
    }
}

unsafe extern "system" fn window_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    unsafe {
        match msg {
            WM_CLOSE => PostQuitMessage(0),
            WM_MOUSEACTIVATE => return MA_NOACTIVATE as _,
            WM_ERASEBKGND => return 1,
            WM_DISPLAYCHANGE => {
                PostMessageW(hwnd, input::FINISH, 0, 0);
            }
            tray::CALLBACK if matches!(lp as u32, WM_LBUTTONUP | WM_RBUTTONUP) => {
                PostMessageW(hwnd, MENU, 0, 0);
            }
            _ if TASKBAR_CREATED.get() == Some(&msg) => {
                PostMessageW(hwnd, READD, 0, 0);
            }
            _ => return DefWindowProcW(hwnd, msg, wp, lp),
        }
        0
    }
}

fn message_loop(hwnd: HWND) -> io::Result<()> {
    let mut tray = tray::Tray::new(hwnd)?;
    let mut input = Some(Input::start(hwnd)?);
    let mut session: Option<Session> = None;
    let mut msg = MSG::default();
    unsafe {
        while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
            match msg.message {
                input::STEP if input.is_some() => {
                    if let Some(&profile) = tray.profiles.get(msg.wParam) {
                        tab(hwnd, &mut session, profile, msg.pt, msg.lParam.signum());
                    }
                }
                input::NAVIGATE => {
                    if let Some(s) = &mut session {
                        let delta = match msg.wParam as u16 {
                            VK_LEFT => -1,
                            VK_RIGHT => 1,
                            VK_UP => -(s.grid.cols as isize),
                            VK_DOWN => s.grid.cols as isize,
                            _ => continue,
                        };
                        s.step(hwnd, delta);
                    }
                }
                input::FINISH => finish(hwnd, &mut session, msg.wParam != 0),
                input::CURSOR_SCREEN => {
                    if let Some(s) = &mut session {
                        s.follow_cursor(hwnd, POINT { x: msg.wParam as i32, y: msg.lParam as i32 });
                    }
                }
                WM_TIMER if msg.wParam == 1 => {
                    if let Some(s) = &mut session {
                        if !input::down(VK_MENU) || !s.refresh_closed(hwnd, GetForegroundWindow()) {
                            finish(hwnd, &mut session, false);
                        } else {
                            let mut cursor = POINT::default();
                            if GetCursorPos(&mut cursor) != 0 {
                                s.follow_cursor(hwnd, cursor);
                            }
                            if s.preview.is_none() && !s.windows.is_empty() {
                                s.show(hwnd);
                            }
                        }
                    }
                }
                WM_MOUSEWHEEL if msg.hwnd == hwnd => {
                    if let Some(s) = &mut session {
                        s.scroll(hwnd, (msg.wParam >> 16) as i16);
                    }
                }
                WM_MOUSEMOVE | WM_MOUSELEAVE | WM_LBUTTONDOWN | WM_LBUTTONUP | WM_MBUTTONDOWN
                | WM_MBUTTONUP
                    if msg.hwnd == hwnd =>
                {
                    let x = msg.lParam as i16 as i32;
                    let y = (msg.lParam >> 16) as i16 as i32;
                    if let Some(s) = &mut session
                        && s.pointer(hwnd, msg.message, x, y)
                    {
                        finish(hwnd, &mut session, true);
                    }
                }
                WM_PAINT if msg.hwnd == hwnd => {
                    if let Some(s) = &session
                        && let Some(panel) = &s.preview
                    {
                        panel.paint(hwnd, &s.grid, &s.windows, s.selected);
                    } else {
                        ValidateRect(hwnd, null());
                    }
                }
                MENU => {
                    finish(hwnd, &mut session, false);
                    match tray.menu(input.is_none()) {
                        tray::EXIT => break,
                        tray::PAUSE => {
                            input = if input.is_some() { None } else { Some(Input::start(hwnd)?) };
                        }
                        _ => {}
                    }
                }
                READD => tray.add()?,
                _ => {
                    DispatchMessageW(&msg);
                }
            }
            if let Some(input) = &mut input {
                input.watch_mouse(
                    session.as_ref().is_some_and(|s| s.preview.is_some() || s.windows.is_empty()),
                );
            }
        }
    }
    Ok(())
}

fn request_admin() -> io::Result<()> {
    if std::env::args_os().nth(1).is_some_and(|arg| arg == "--elevated") {
        return Err(io::Error::other("Windows 未授予管理员权限。"));
    }
    let exe: Vec<_> = std::env::current_exe()?.as_os_str().encode_wide().chain([0]).collect();
    let mut launch = SHELLEXECUTEINFOW {
        cbSize: size_of::<SHELLEXECUTEINFOW>() as _,
        fMask: SEE_MASK_NOASYNC | SEE_MASK_FLAG_NO_UI,
        lpVerb: w!("runas"),
        lpFile: exe.as_ptr(),
        lpParameters: w!("--elevated"),
        nShow: SW_SHOWNORMAL,
        ..Default::default()
    };
    if unsafe { ShellExecuteExW(&mut launch) } == 0 {
        let err = io::Error::last_os_error();
        if err.raw_os_error() != Some(ERROR_CANCELLED as i32) {
            return Err(err);
        }
    }
    Ok(())
}

fn run() -> io::Result<()> {
    unsafe {
        SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        if !FindWindowW(WINDOW_CLASS, null()).is_null() {
            return Ok(());
        }
        if IsUserAnAdmin() == 0 {
            return request_admin();
        }
        let instance = CreateMutexW(null(), 0, w!("Local\\ToolsPlay.AltTabPerMonitor"));
        if instance.is_null() {
            return Err(io::Error::last_os_error());
        }
        if GetLastError() == ERROR_ALREADY_EXISTS {
            CloseHandle(instance);
            return Ok(());
        }
        let class = WNDCLASSW {
            lpfnWndProc: Some(window_proc),
            hInstance: GetModuleHandleW(null()),
            hCursor: LoadCursorW(null_mut(), IDC_ARROW),
            lpszClassName: WINDOW_CLASS,
            ..Default::default()
        };
        if RegisterClassW(&class) == 0 {
            return Err(io::Error::last_os_error());
        }
        let hwnd = CreateWindowExW(
            WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_NOACTIVATE,
            class.lpszClassName,
            w!("按屏切换窗口"),
            WS_POPUP,
            0,
            0,
            0,
            0,
            null_mut(),
            null_mut(),
            class.hInstance,
            null(),
        );
        if hwnd.is_null() {
            return Err(io::Error::last_os_error());
        }
        TASKBAR_CREATED.get_or_init(|| RegisterWindowMessageW(w!("TaskbarCreated")));
        DwmSetWindowAttribute(
            hwnd,
            DWMWA_WINDOW_CORNER_PREFERENCE as _,
            (&DWMWCP_ROUND as *const i32).cast(),
            4,
        );
        DwmSetWindowAttribute(hwnd, DWMWA_TRANSITIONS_FORCEDISABLED as _, (&1i32 as *const i32).cast(), 4);
        BufferedPaintInit();
        let result = message_loop(hwnd);
        BufferedPaintUnInit();
        DestroyWindow(hwnd);
        CloseHandle(instance);
        result
    }
}

fn main() {
    if let Err(err) = run() {
        let text: Vec<_> = format!("无法启用按屏切换窗口。\n{err}\0").encode_utf16().collect();
        unsafe {
            MessageBoxW(null_mut(), text.as_ptr(), w!("按屏切换窗口"), MB_ICONERROR);
        }
        std::process::exit(1);
    }
}
