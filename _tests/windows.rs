use super::*;
use std::{thread::sleep, time::Duration};
use windows_sys::core::PCWSTR;

struct Fixture(HWND);

impl Drop for Fixture {
    fn drop(&mut self) {
        unsafe {
            DestroyWindow(self.0);
        }
    }
}

fn fixture(title: PCWSTR, work: RECT, style: u32) -> Fixture {
    unsafe {
        let handle = CreateWindowExW(
            style,
            w!("STATIC"),
            title,
            WS_POPUP | WS_CAPTION | 1 | 0x200,
            work.left + 24,
            work.top + 32,
            460,
            280,
            null_mut(),
            null_mut(),
            GetModuleHandleW(null()),
            null(),
        );
        assert!(!handle.is_null());
        ShowWindow(handle, SW_SHOWNOACTIVATE);
        UpdateWindow(handle);
        Fixture(handle)
    }
}

fn screens() -> Vec<RECT> {
    unsafe extern "system" fn collect(_: HMONITOR, _: HDC, r: *mut RECT, data: LPARAM) -> i32 {
        unsafe {
            (*(data as *mut Vec<RECT>)).push(*r);
        }
        1
    }
    let mut list = Vec::new();
    unsafe {
        EnumDisplayMonitors(null_mut(), null(), Some(collect), &raw mut list as LPARAM);
    }
    list
}

#[test]
#[ignore = "需要交互式双屏桌面，短暂创建测试窗口"]
fn live_dual_monitor() {
    unsafe {
        SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let displays = screens();
        assert!(displays.len() >= 2);
        let a = fixture(w!("窗口 A"), displays[0], WS_EX_APPWINDOW);
        let b = fixture(w!("窗口 B"), displays[1], WS_EX_APPWINDOW);
        let tool = fixture(w!("浮动工具栏"), displays[0], WS_EX_TOOLWINDOW);
        let hidden = fixture(w!("已隐藏"), displays[0], WS_EX_APPWINDOW);
        ShowWindow(hidden.0, SW_HIDE);
        ShowWindow(a.0, SW_SHOWMINNOACTIVE);
        assert_ne!(IsIconic(a.0), 0);
        let first = MonitorFromRect(&displays[0], MONITOR_DEFAULTTONULL);
        let second = MonitorFromRect(&displays[1], MONITOR_DEFAULTTONULL);
        assert_ne!(first, second);
        let test_windows = |filter| {
            Window::list(filter, b.0)
                .iter()
                .map(|w| w.hwnd)
                .filter(|&h| [a.0, b.0, tool.0, hidden.0].contains(&h))
                .collect::<Vec<_>>()
        };
        assert_eq!(test_windows(Some(first)), [a.0]);
        assert_eq!(test_windows(Some(second)), [b.0]);
        assert_eq!(test_windows(None), [b.0, a.0]);
        let before = Window::list(Some(second), b.0);
        SetWindowPos(
            b.0,
            null_mut(),
            displays[0].left + 60,
            displays[0].top + 60,
            0,
            0,
            SWP_NOACTIVATE | SWP_NOSIZE | SWP_NOZORDER,
        );
        assert!(!before[0].activate(Some(second)));
        assert_eq!(test_windows(Some(second)), []);
        assert_eq!(test_windows(Some(first)), [b.0, a.0]);
        drop(b);
        assert!(!before[0].activate(None));
    }
}

#[test]
#[ignore = "短暂展示只含测试窗口的预览，供实窗检查"]
fn preview() {
    unsafe {
        SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        BufferedPaintInit();
        let (work, filter) = Profile::DEFAULTS[0].screens().unwrap();
        let a = fixture(w!("City · 场景编辑器"), work, WS_EX_APPWINDOW);
        let b = fixture(w!("Surface.shader — 着色器编辑器"), work, WS_EX_APPWINDOW);
        let c = fixture(w!("截图 & 参考素材"), work, WS_EX_APPWINDOW);
        let host = fixture(
            w!("AltTabPerMonitor Preview Test"),
            work,
            WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_NOACTIVATE,
        );
        SetWindowLongW(host.0, GWL_STYLE, WS_POPUP as i32);
        ShowWindow(host.0, SW_HIDE);
        let mut session = Session::begin(Profile::DEFAULTS[0], false).unwrap();
        session.windows =
            Window::list(filter, a.0).into_iter().filter(|w| [a.0, b.0, c.0].contains(&w.hwnd)).collect();
        assert_eq!(session.windows.len(), 3);
        session.grid = Grid::new(work, GetDpiForWindow(host.0) as i32, 3, false);
        session.selected = 1;
        session.show(host.0);
        let panel = session.preview.as_ref().unwrap();
        panel.paint(host.0, &session.grid, &session.windows, session.selected);
        DwmFlush();
        sleep(Duration::from_millis(950));
        drop(session);
        BufferedPaintUnInit();
    }
}
