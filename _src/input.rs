use std::{
    cell::Cell,
    io,
    ptr::{null, null_mut},
    sync::mpsc,
    thread,
};
use windows_sys::Win32::{
    Foundation::*,
    Graphics::Gdi::{HMONITOR, MONITOR_DEFAULTTONEAREST, MonitorFromPoint},
    System::{LibraryLoader::GetModuleHandleW, Threading::GetCurrentThreadId},
    UI::{Input::KeyboardAndMouse::*, WindowsAndMessaging::*},
};

pub const STEP: u32 = WM_APP + 1;
pub const NAVIGATE: u32 = WM_APP + 2;
pub const FINISH: u32 = WM_APP + 3;
const WATCH_MOUSE: u32 = WM_APP + 7;
pub const CURSOR_SCREEN: u32 = WM_APP + 8;

thread_local! {
    static TARGET: Cell<HWND> = const { Cell::new(null_mut()) };
    static LAST_SCREEN: Cell<HMONITOR> = const { Cell::new(null_mut()) };
    static KEYS: Cell<Shortcuts> = Cell::new(Shortcuts::default());
}

pub fn down(key: u16) -> bool {
    unsafe { GetAsyncKeyState(key as i32) < 0 }
}

fn suppress_menu() {
    let pair = [0, KEYEVENTF_KEYUP].map(|flags| INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: 0xe8, // 未分配的虚键，避免系统把被拦截的组合键当成单按 Alt 或 Win。
                dwFlags: flags,
                ..Default::default()
            },
        },
    });
    unsafe {
        SendInput(2, pair.as_ptr(), size_of::<INPUT>() as _);
    }
}

#[derive(Debug, PartialEq)]
pub enum Action {
    Pass,
    Swallow,
    Step(bool, isize),
    Navigate(u16),
    Cancel,
    Confirm,
    Release,
}

#[derive(Clone, Copy, Default)]
pub struct Shortcuts {
    switching: bool,
    swallowed: u64,
}

impl Shortcuts {
    pub fn route(&mut self, key: u16, flags: u32, pressed: impl Fn(u16) -> bool) -> Action {
        let up = flags & LLKHF_UP != 0;
        if matches!(key, VK_LMENU | VK_RMENU | VK_MENU) {
            if up
                && self.switching
                && !(key == VK_LMENU && pressed(VK_RMENU) || key == VK_RMENU && pressed(VK_LMENU))
            {
                self.switching = false;
                return Action::Release;
            }
            return Action::Pass;
        }
        if !matches!(key, VK_TAB | VK_ESCAPE | VK_RETURN | VK_LEFT | VK_RIGHT | VK_UP | VK_DOWN) {
            return Action::Pass;
        }
        let bit = 1u64 << key;
        if up {
            if self.swallowed & bit == 0 {
                return Action::Pass;
            }
            self.swallowed &= !bit;
            return Action::Swallow;
        }
        if flags & LLKHF_ALTDOWN == 0 || pressed(VK_CONTROL) {
            return Action::Pass;
        }
        let action = match key {
            VK_TAB => {
                self.switching = true;
                Action::Step(pressed(VK_LWIN) || pressed(VK_RWIN), if pressed(VK_SHIFT) { -1 } else { 1 })
            }
            _ if !self.switching => return Action::Pass,
            VK_RETURN | VK_ESCAPE => {
                self.switching = false;
                if key == VK_RETURN { Action::Confirm } else { Action::Cancel }
            }
            _ => Action::Navigate(key),
        };
        self.swallowed |= bit;
        action
    }
}

fn intercept(key: u16, flags: u32) -> bool {
    let mut keys = KEYS.get();
    let started = keys.switching;
    let action = keys.route(key, flags, down);
    KEYS.set(keys);
    let post = |message, param, delta| unsafe { PostMessageW(TARGET.get(), message, param, delta) != 0 };
    match action {
        Action::Pass => false,
        Action::Swallow => true,
        Action::Step(win, delta) => {
            if !post(STEP, win as usize, delta) {
                KEYS.set(Shortcuts::default());
                return false;
            }
            if !started {
                suppress_menu();
            }
            true
        }
        Action::Navigate(k) => post(NAVIGATE, k as usize, 0),
        Action::Cancel => post(FINISH, 0, 0),
        Action::Confirm => post(FINISH, 1, 0),
        Action::Release => {
            post(FINISH, 1, 0);
            false
        }
    }
}

unsafe extern "system" fn hook(code: i32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    unsafe {
        if code == HC_ACTION as i32 {
            let event = &*(lp as *const KBDLLHOOKSTRUCT);
            if intercept(event.vkCode as u16, event.flags) {
                return 1;
            }
        }
        CallNextHookEx(null_mut(), code, wp, lp)
    }
}

pub fn notify_screen_change(target: HWND, cursor: POINT) {
    unsafe {
        let screen = MonitorFromPoint(cursor, MONITOR_DEFAULTTONEAREST);
        if LAST_SCREEN.replace(screen) != screen {
            PostMessageW(target, CURSOR_SCREEN, cursor.x as _, cursor.y as _);
        }
    }
}

unsafe extern "system" fn mouse_hook(code: i32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    unsafe {
        if code == HC_ACTION as i32 && KEYS.get().switching {
            let target = TARGET.get();
            let event = &*(lp as *const MSLLHOOKSTRUCT);
            if wp == WM_MOUSEMOVE as usize {
                notify_screen_change(target, event.pt);
            } else if wp == WM_MOUSEWHEEL as usize
                && IsWindowVisible(target) != 0
                && PostMessageW(target, WM_MOUSEWHEEL, event.mouseData as _, 0) != 0
            {
                return 1;
            }
        }
        CallNextHookEx(null_mut(), code, wp, lp)
    }
}

pub struct Input {
    id: u32,
    worker: Option<thread::JoinHandle<()>>,
    watching_mouse: bool,
}

impl Input {
    pub fn start(hwnd: HWND) -> io::Result<Self> {
        let (tx, rx) = mpsc::sync_channel(1);
        let handle = hwnd as usize;
        let worker = thread::Builder::new().spawn(move || unsafe {
            TARGET.set(handle as HWND);
            let mut msg = MSG::default();
            PeekMessageW(&mut msg, null_mut(), 0, 0, PM_NOREMOVE);
            let module = GetModuleHandleW(null());
            let keyboard = SetWindowsHookExW(WH_KEYBOARD_LL, Some(hook), module, 0);
            if keyboard.is_null() {
                let _ = tx.send(Err(io::Error::last_os_error()));
                return;
            }
            let mut mouse: HHOOK = null_mut();
            if tx.send(Ok(GetCurrentThreadId())).is_ok() {
                while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
                    if msg.message != WATCH_MOUSE {
                        DispatchMessageW(&msg);
                    } else if msg.wParam != 0 && mouse.is_null() {
                        LAST_SCREEN.set(null_mut());
                        mouse = SetWindowsHookExW(WH_MOUSE_LL, Some(mouse_hook), module, 0);
                    } else if msg.wParam == 0 && !mouse.is_null() {
                        UnhookWindowsHookEx(mouse);
                        mouse = null_mut();
                    }
                }
            }
            if !mouse.is_null() {
                UnhookWindowsHookEx(mouse);
            }
            UnhookWindowsHookEx(keyboard);
        })?;
        let id = rx.recv().map_err(io::Error::other)??;
        Ok(Self { id, worker: Some(worker), watching_mouse: false })
    }

    pub fn watch_mouse(&mut self, active: bool) {
        if self.watching_mouse != active
            && unsafe { PostThreadMessageW(self.id, WATCH_MOUSE, active as _, 0) } != 0
        {
            self.watching_mouse = active;
        }
    }
}

impl Drop for Input {
    fn drop(&mut self) {
        if unsafe { PostThreadMessageW(self.id, WM_QUIT, 0, 0) } != 0
            && let Some(worker) = self.worker.take()
        {
            let _ = worker.join();
        }
    }
}
