use crate::desktop::{Profile, Scope};
use std::{
    io,
    os::windows::ffi::OsStrExt,
    path::{Path, PathBuf},
    ptr::{null, null_mut},
};
use windows_sys::{
    Win32::{
        Foundation::*,
        System::{Registry::*, WindowsProgramming::*},
        UI::{Shell::*, WindowsAndMessaging::*},
    },
    core::{PCWSTR, w},
};

pub const CALLBACK: u32 = WM_APP + 4;
pub const PAUSE: i32 = 1;
pub const EXIT: i32 = 2;
const STARTUP: i32 = 3;
const RUN_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const RUN_NAME: PCWSTR = w!("AltTabPerMonitor");
const KEYS: [PCWSTR; 2] = [w!("Alt+Tab"), w!("Win+Alt+Tab")];

pub struct Startup {
    key: Vec<u16>,
    command: Vec<u16>,
}

impl Startup {
    pub fn new(key: &str, exe: &Path) -> Self {
        let key = key.encode_utf16().chain([0]).collect();
        let quote = b'"' as u16;
        let command = [quote].into_iter().chain(exe.as_os_str().encode_wide()).chain([quote, 0]).collect();
        Self { key, command }
    }

    pub fn append_to(&self, menu: HMENU) -> io::Result<bool> {
        let enabled = self.enabled();
        let (flags, label) = match enabled {
            Ok(true) => (MF_CHECKED, w!("开机自启")),
            Ok(false) => (MF_STRING, w!("开机自启")),
            Err(_) => (MF_GRAYED, w!("开机自启（读取失败）")),
        };
        unsafe {
            AppendMenuW(menu, flags, STARTUP as _, label);
        }
        enabled
    }

    fn enabled(&self) -> io::Result<bool> {
        let mut data = [0u16; 261];
        let mut bytes = size_of_val(&data) as u32;
        let status = unsafe {
            RegGetValueW(
                HKEY_CURRENT_USER,
                self.key.as_ptr(),
                RUN_NAME,
                RRF_RT_REG_SZ,
                null_mut(),
                data.as_mut_ptr().cast(),
                &mut bytes,
            )
        };
        match status {
            ERROR_FILE_NOT_FOUND => Ok(false),
            ERROR_SUCCESS => Ok(data[..bytes as usize / 2] == self.command),
            code => Err(io::Error::from_raw_os_error(code as i32)),
        }
    }

    pub fn set(&self, enabled: bool) -> io::Result<()> {
        if self.enabled()? == enabled {
            return Ok(());
        }
        let status = if enabled {
            if self.command.len() > 261 {
                return Err(io::Error::other("程序路径过长，请将 EXE 移至较短的目录后再试。"));
            }
            unsafe {
                RegSetKeyValueW(
                    HKEY_CURRENT_USER,
                    self.key.as_ptr(),
                    RUN_NAME,
                    REG_SZ,
                    self.command.as_ptr().cast(),
                    size_of_val(self.command.as_slice()) as u32,
                )
            }
        } else {
            unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, self.key.as_ptr(), RUN_NAME) }
        };
        if status != ERROR_SUCCESS && (enabled || status != ERROR_FILE_NOT_FOUND) {
            return Err(io::Error::from_raw_os_error(status as i32));
        }
        Ok(())
    }
}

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
    startup: Startup,
    pub profiles: [Profile; 2],
}

impl Tray {
    pub fn new(hwnd: HWND) -> io::Result<Self> {
        let exe = std::env::current_exe()?;
        let startup = Startup::new(RUN_KEY, &exe);
        let path = exe.with_extension("ini");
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
            let tray = Self { data, path, startup, profiles };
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
            let startup = self.startup.append_to(menu);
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
            if choice == STARTUP {
                if let Err(err) = startup.and_then(|checked| self.startup.set(!checked)) {
                    let message: Vec<_> = format!("无法更改开机自启设置。\n{err}\0").encode_utf16().collect();
                    MessageBoxW(hwnd, message.as_ptr(), w!("按屏切换窗口"), MB_ICONWARNING);
                }
            } else if apply_choice(&self.path, &mut self.profiles, choice).is_err() {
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
