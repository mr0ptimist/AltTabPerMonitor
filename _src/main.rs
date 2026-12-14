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
use panel::{Grid, Panel};
use std::{
    io,
    ptr::{null, null_mut},
    sync::OnceLock,
};
use windows_sys::{
    Win32::{
        Foundation::*,
        Graphics::{Dwm::*, Gdi::*},
        System::{LibraryLoader::GetModuleHandleW, Threading::CreateMutexW},
        UI::{
            Controls::{BufferedPaintInit, BufferedPaintUnInit},
            HiDpi::*,
            Input::KeyboardAndMouse::*,
            WindowsAndMessaging::*,
        },
    },
    core::w,
};

const MENU: u32 = WM_APP + 5;
const READD: u32 = WM_APP + 6;
static TASKBAR_CREATED: OnceLock<u32> = OnceLock::new();

struct Session {
    original: HWND,
    filter: Option<HMONITOR>,
    windows: Vec<Window>,
    grid: Grid,
    selected: usize,
    preview: Option<Panel>,
}

impl Session {
    fn begin(profile: Profile, reverse: bool) -> Option<Self> {
        let (work, filter) = profile.screens()?;
        let original = unsafe { GetForegroundWindow() };
        let windows = Window::list(filter, original);
        let local = windows.first().is_some_and(|w| w.hwnd == original);
        let selected = start_index(windows.len(), local, reverse)?;
        let (mut dpi, mut dy) = (96, 96);
        unsafe {
            let monitor = MonitorFromRect(&work, MONITOR_DEFAULTTONEAREST);
            GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut dpi, &mut dy);
        }
        let grid = Grid::new(work, dpi as i32, windows.len(), filter.is_none());
        Some(Self { original, filter, windows, grid, selected, preview: None })
    }

    fn step(&mut self, hwnd: HWND, delta: isize) {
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

    fn show(&mut self, hwnd: HWND) {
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

fn finish(hwnd: HWND, session: &mut Option<Session>, commit: bool) {
    if let Some(s) = session.take() {
        unsafe {
            KillTimer(hwnd, 1);
            ShowWindow(hwnd, SW_HIDE);
            if commit && GetForegroundWindow() == s.original {
                s.windows[s.selected].activate(s.filter);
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
                    let delta = msg.lParam.signum();
                    if let Some(s) = &mut session {
                        s.step(hwnd, delta);
                    } else if let Some(&profile) = tray.profiles.get(msg.wParam) {
                        session = Session::begin(profile, delta < 0);
                        if session.is_some() {
                            SetTimer(hwnd, 1, 100, None);
                        }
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
                WM_TIMER if msg.wParam == 1 => {
                    if let Some(s) = &mut session {
                        if !input::down(VK_MENU) || GetForegroundWindow() != s.original {
                            finish(hwnd, &mut session, false);
                        } else if s.preview.is_none() {
                            s.show(hwnd);
                        }
                    }
                }
                WM_MOUSEWHEEL if msg.hwnd == hwnd => {
                    if let Some(s) = &mut session {
                        s.scroll(hwnd, (msg.wParam >> 16) as i16);
                    }
                }
                WM_LBUTTONUP => {
                    if let Some(s) = &mut session {
                        let x = msg.lParam as i16 as i32;
                        let y = (msg.lParam >> 16) as i16 as i32;
                        if let Some(i) = s.grid.hit(x, y) {
                            s.selected = i;
                            finish(hwnd, &mut session, true);
                        }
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
                input.watch_wheel(session.as_ref().is_some_and(|s| s.preview.is_some()));
            }
        }
    }
    Ok(())
}

fn run() -> io::Result<()> {
    unsafe {
        SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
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
            lpszClassName: w!("ToolsPlay.AltTabPerMonitor"),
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
