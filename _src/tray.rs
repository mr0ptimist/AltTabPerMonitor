use crate::desktop::{Profile, Scope};
use std::{
    io,
    os::windows::ffi::OsStrExt,
    path::{Path, PathBuf},
    ptr::null,
};
use windows_sys::{
    Win32::{
        Foundation::*,
        System::WindowsProgramming::*,
        UI::{Shell::*, WindowsAndMessaging::*},
    },
    core::{PCWSTR, w},
};

pub const CALLBACK: u32 = WM_APP + 4;
pub const PAUSE: i32 = 1;
pub const EXIT: i32 = 2;
const KEYS: [PCWSTR; 2] = [w!("Alt+Tab"), w!("Win+Alt+Tab")];

fn wide_path(path: &Path) -> Vec<u16> {
    path.as_os_str().encode_wide().chain([0]).collect()
}

pub fn read_profiles(path: &Path) -> [Profile; 2] {
    let path = wide_path(path);
    let mut profiles = Profile::DEFAULTS;
    unsafe {
        for (p, key) in profiles.iter_mut().zip(KEYS) {
            p.primary = GetPrivateProfileIntW(key, w!("Primary"), p.primary as i32, path.as_ptr()) != 0;
            p.scope = match GetPrivateProfileIntW(key, w!("Scope"), p.scope as i32, path.as_ptr()) {
                0 => Scope::Cursor,
                1 => Scope::All,
                2 => Scope::ExceptPrimary,
                _ => p.scope,
            };
        }
    }
    profiles
}

pub fn apply_choice(path: &Path, profiles: &mut [Profile; 2], choice: i32) -> io::Result<()> {
    if !matches!(choice, 10..=14 | 20..=24) {
        return Ok(());
    }
    unsafe {
        let i = (choice / 10 - 1) as usize;
        let p = &mut profiles[i];
        let setting = choice % 10;
        let (field, value) = if setting <= 1 {
            p.primary = setting == 1;
            (w!("Primary"), setting)
        } else {
            p.scope = [Scope::Cursor, Scope::All, Scope::ExceptPrimary][(setting - 2) as usize];
            (w!("Scope"), setting - 2)
        };
        let number = [b'0' as u16 + value as u16, 0];
        if WritePrivateProfileStringW(KEYS[i], field, number.as_ptr(), wide_path(path).as_ptr()) == 0 {
            return Err(io::Error::last_os_error());
        }
    }
    Ok(())
}

pub struct Tray {
    data: NOTIFYICONDATAW,
    path: PathBuf,
    pub profiles: [Profile; 2],
}

impl Tray {
    pub fn new(hwnd: HWND) -> io::Result<Self> {
        let path = std::env::current_exe()?.with_extension("ini");
        let profiles = read_profiles(&path);
        unsafe {
            let mut stock =
                SHSTOCKICONINFO { cbSize: size_of::<SHSTOCKICONINFO>() as _, ..Default::default() };
            SHGetStockIconInfo(SIID_DESKTOPPC, SHGSI_ICON | SHGSI_SMALLICON, &mut stock);
            let mut data = NOTIFYICONDATAW {
                cbSize: size_of::<NOTIFYICONDATAW>() as _,
                hWnd: hwnd,
                uID: 1,
                uFlags: NIF_ICON | NIF_MESSAGE | NIF_TIP,
                uCallbackMessage: CALLBACK,
                hIcon: stock.hIcon,
                ..Default::default()
            };
            for (to, ch) in data.szTip.iter_mut().zip("按屏切换窗口 · Alt+Tab".encode_utf16()) {
                *to = ch;
            }
            let tray = Self { data, path, profiles };
            tray.add()?;
            Ok(tray)
        }
    }

    pub fn add(&self) -> io::Result<()> {
        if unsafe {
            Shell_NotifyIconW(NIM_ADD, &self.data) == 0 && Shell_NotifyIconW(NIM_MODIFY, &self.data) == 0
        } {
            return Err(io::Error::other("无法创建托盘图标"));
        }
        Ok(())
    }

    pub fn menu(&mut self, paused: bool) -> i32 {
        unsafe {
            let hwnd = self.data.hWnd;
            let menu = CreatePopupMenu();
            for (i, (p, key)) in self.profiles.iter().zip(KEYS).enumerate() {
                let sub = CreatePopupMenu();
                let base = 10 * (i + 1);
                let item = |id, label, checked| {
                    AppendMenuW(sub, if checked { MF_CHECKED } else { MF_STRING }, base + id, label);
                };
                item(0, w!("浮层跟随鼠标"), !p.primary);
                item(1, w!("浮层固定在主屏"), p.primary);
                AppendMenuW(sub, MF_SEPARATOR, 0, null());
                item(2, w!("只列鼠标所在屏的窗口"), p.scope == Scope::Cursor);
                item(3, w!("列出全部屏幕的窗口"), p.scope == Scope::All);
                item(4, w!("主屏列出全部，副屏只列本屏"), p.scope == Scope::ExceptPrimary);
                AppendMenuW(menu, MF_POPUP, sub as usize, key);
            }
            AppendMenuW(menu, MF_SEPARATOR, 0, null());
            AppendMenuW(
                menu,
                MF_STRING,
                PAUSE as _,
                if paused { w!("恢复按屏切换") } else { w!("暂停，使用系统切换器") },
            );
            AppendMenuW(menu, MF_STRING, EXIT as _, w!("退出"));
            let mut pt = POINT::default();
            GetCursorPos(&mut pt);
            SetForegroundWindow(hwnd);
            let choice = TrackPopupMenu(menu, TPM_RETURNCMD | TPM_RIGHTBUTTON, pt.x, pt.y, 0, hwnd, null());
            PostMessageW(hwnd, WM_NULL, 0, 0);
            DestroyMenu(menu);
            if apply_choice(&self.path, &mut self.profiles, choice).is_err() {
                MessageBoxW(
                    hwnd,
                    w!("设置已生效，但程序目录无法写入。重启后将恢复原设置。"),
                    w!("按屏切换窗口"),
                    MB_ICONWARNING,
                );
            }
            choice
        }
    }
}

impl Drop for Tray {
    fn drop(&mut self) {
        unsafe {
            Shell_NotifyIconW(NIM_DELETE, &self.data);
            DestroyIcon(self.data.hIcon);
        }
    }
}
