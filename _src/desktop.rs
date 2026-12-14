use windows_sys::Win32::{
    Foundation::*,
    Graphics::{Dwm::*, Gdi::*},
    UI::{Input::KeyboardAndMouse::IsWindowEnabled, WindowsAndMessaging::*},
};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Scope {
    Cursor = 0,
    All = 1,
    ExceptPrimary = 2,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Profile {
    pub primary: bool,
    pub scope: Scope,
}

impl Profile {
    pub const DEFAULTS: [Self; 2] =
        [Self { primary: false, scope: Scope::Cursor }, Self { primary: true, scope: Scope::All }];

    pub fn targets(self, cursor: HMONITOR, primary: HMONITOR) -> (HMONITOR, Option<HMONITOR>) {
        let local = self.scope == Scope::Cursor || (self.scope == Scope::ExceptPrimary && cursor != primary);
        (if self.primary { primary } else { cursor }, local.then_some(cursor))
    }

    pub fn screens(self) -> Option<(RECT, Option<HMONITOR>)> {
        unsafe {
            let mut cursor = POINT::default();
            if GetCursorPos(&mut cursor) == 0 {
                return None;
            }
            let (display, filter) = self.targets(
                MonitorFromPoint(cursor, MONITOR_DEFAULTTONEAREST),
                MonitorFromPoint(POINT::default(), MONITOR_DEFAULTTOPRIMARY),
            );
            let mut info = MONITORINFO { cbSize: size_of::<MONITORINFO>() as _, ..Default::default() };
            (GetMonitorInfoW(display, &mut info) != 0).then_some((info.rcWork, filter))
        }
    }
}

pub fn start_index(count: usize, foreground_in_list: bool, reverse: bool) -> Option<usize> {
    match count {
        0 => None,
        _ if reverse => Some(count - 1),
        _ => Some(usize::from(foreground_in_list && count > 1)),
    }
}

pub fn advance(index: usize, count: usize, delta: isize) -> usize {
    (index as isize + delta).rem_euclid(count as isize) as usize
}

pub struct Window {
    pub hwnd: HWND,
    pub title: Vec<u16>,
    pid: u32,
    closing: bool,
}

fn visible(hwnd: HWND) -> bool {
    unsafe {
        if IsWindowVisible(hwnd) == 0 {
            return false;
        }
        let mut cloaked = 0u32;
        DwmGetWindowAttribute(hwnd, DWMWA_CLOAKED as _, (&raw mut cloaked).cast(), 4);
        cloaked == 0
    }
}

fn candidate(hwnd: HWND, filter: Option<HMONITOR>) -> bool {
    unsafe {
        if !visible(hwnd) || IsWindowEnabled(hwnd) == 0 || hwnd == GetShellWindow() {
            return false;
        }
        if filter.is_some_and(|screen| MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST) != screen) {
            return false;
        }
        let style = GetWindowLongW(hwnd, GWL_EXSTYLE) as u32;
        if style & WS_EX_APPWINDOW == 0 {
            if style & (WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE) != 0 {
                return false;
            }
            let owner = GetWindow(hwnd, GW_OWNER);
            if !owner.is_null() && visible(owner) && IsWindowEnabled(owner) != 0 {
                return false;
            }
        }
        let mut name = [0u16; 128];
        let len = GetClassNameW(hwnd, name.as_mut_ptr(), name.len() as _) as usize;
        !matches!(
            String::from_utf16_lossy(&name[..len]).as_str(),
            "Progman" | "WorkerW" | "Shell_TrayWnd" | "Shell_SecondaryTrayWnd"
        )
    }
}

impl Window {
    pub fn list(filter: Option<HMONITOR>, foreground: HWND) -> Vec<Self> {
        unsafe extern "system" fn collect(hwnd: HWND, data: LPARAM) -> i32 {
            unsafe {
                let (filter, windows) = &mut *(data as *mut (Option<HMONITOR>, Vec<Window>));
                if candidate(hwnd, *filter) {
                    let mut pid = 0;
                    GetWindowThreadProcessId(hwnd, &mut pid);
                    let mut title = [0; 1024];
                    let n = GetWindowTextW(hwnd, title.as_mut_ptr(), title.len() as _);
                    if n > 0 && pid != 0 {
                        windows.push(Window {
                            hwnd,
                            pid,
                            title: title[..n as usize].to_vec(),
                            closing: false,
                        });
                    }
                }
                1
            }
        }
        let mut data = (filter, Vec::<Self>::new());
        unsafe {
            EnumWindows(Some(collect), &raw mut data as LPARAM);
        }
        let mut items = data.1;
        if let Some(i) = items.iter().position(|w| w.hwnd == foreground) {
            items[..=i].rotate_right(1); // 置顶窗口可能排在前台窗口之前。
        }
        items
    }

    fn same_process(&self) -> bool {
        unsafe {
            let mut pid = 0;
            GetWindowThreadProcessId(self.hwnd, &mut pid);
            pid == self.pid
        }
    }

    pub fn request_close(&mut self, filter: Option<HMONITOR>) {
        if self.same_process() && candidate(self.hwnd, filter) {
            self.closing = unsafe { PostMessageW(self.hwnd, WM_CLOSE, 0, 0) != 0 };
        }
    }

    pub fn closed(&self) -> bool {
        self.closing && (!self.same_process() || !visible(self.hwnd))
    }

    pub fn activate(&self, filter: Option<HMONITOR>) -> bool {
        unsafe {
            if !self.same_process() || !candidate(self.hwnd, filter) {
                return false;
            }
            if IsIconic(self.hwnd) != 0 {
                ShowWindowAsync(self.hwnd, SW_RESTORE);
            }
            SetForegroundWindow(self.hwnd) != 0
        }
    }
}
