use super::*;
use std::{thread::sleep, time::Duration};
use windows_sys::core::PCWSTR;

#[test]
fn startup_follows_the_registered_executable() {
    use crate::tray::Startup;
    use std::path::Path;
    use windows_sys::Win32::System::Registry::*;

    let checked = |startup: &Startup| unsafe {
        let menu = CreatePopupMenu();
        let enabled = startup.append_to(menu).unwrap();
        let mut text = [0; 32];
        let n = GetMenuStringW(menu, 0, text.as_mut_ptr(), text.len() as _, MF_BYPOSITION);
        let flags = GetMenuState(menu, 0, MF_BYPOSITION);
        DestroyMenu(menu);
        assert_eq!(String::from_utf16_lossy(&text[..n as usize]), "开机自启");
        assert_eq!(flags & MF_GRAYED, 0);
        assert_eq!(flags & MF_CHECKED != 0, enabled);
        enabled
    };

    let name = format!(r"Software\AltTabPerMonitor-Test-{}", std::process::id());
    let key: Vec<_> = name.encode_utf16().chain([0]).collect();
    let exe = Path::new(r"C:\窗口 工具\AltTabPerMonitor.exe");
    let app = Startup::new(&name, exe);
    assert!(!checked(&app));
    app.set(true).unwrap();
    assert!(checked(&Startup::new(&name, exe)));
    let mut data = [0u16; 261];
    let mut bytes = size_of_val(&data) as u32;
    let result = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            key.as_ptr(),
            w!("AltTabPerMonitor"),
            RRF_RT_REG_SZ,
            null_mut(),
            data.as_mut_ptr().cast(),
            &mut bytes,
        )
    };
    assert_eq!(result, ERROR_SUCCESS);
    assert_eq!(String::from_utf16(&data[..bytes as usize / 2]).unwrap(), format!("\"{}\"\0", exe.display()));
    let moved = Startup::new(&name, Path::new(r"D:\Apps\AltTabPerMonitor.exe"));
    assert!(!checked(&moved));
    moved.set(true).unwrap();
    assert!(!checked(&app));
    app.set(false).unwrap();
    assert!(checked(&moved));
    moved.set(false).unwrap();
    assert!(!checked(&moved));
    assert_eq!(unsafe { RegDeleteKeyW(HKEY_CURRENT_USER, key.as_ptr()) }, ERROR_SUCCESS);
}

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
#[ignore = "需要交互式双屏桌面，使用测试窗口验证按住 Alt 跨屏切换"]
fn cursor_moves_the_preview_without_another_tab() {
    unsafe {
        SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let displays = screens();
        assert!(displays.len() >= 2);
        let _a = fixture(w!("窗口 A"), displays[0], WS_EX_APPWINDOW);
        let _b = fixture(w!("窗口 B"), displays[1], WS_EX_APPWINDOW);
        let host = fixture(
            w!("AltTabPerMonitor Monitor Test"),
            displays[0],
            WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_LAYERED,
        );
        assert_ne!(SetLayeredWindowAttributes(host.0, 0, 0, LWA_ALPHA), 0);
        ShowWindow(host.0, SW_HIDE);
        let point = |r: RECT| POINT { x: r.left + 50, y: r.top + 50 };
        let (a, b) = (point(displays[0]), point(displays[1]));
        let [local, global] = Profile::DEFAULTS;
        let first = MonitorFromRect(&displays[0], MONITOR_DEFAULTTONULL);
        let second = MonitorFromRect(&displays[1], MONITOR_DEFAULTTONULL);
        let main = MonitorFromPoint(POINT::default(), MONITOR_DEFAULTTOPRIMARY);
        let check = |expected| {
            assert_ne!(IsWindowVisible(host.0), 0);
            assert_eq!(MonitorFromWindow(host.0, MONITOR_DEFAULTTONULL), expected);
        };
        let move_to = |session: &mut Session, point: POINT| {
            input::notify_screen_change(host.0, point);
            let mut msg = MSG::default();
            let event = input::CURSOR_SCREEN;
            if PeekMessageW(&mut msg, host.0, event, event, PM_REMOVE) == 0 {
                return false;
            }
            session.follow_cursor(host.0, POINT { x: msg.wParam as i32, y: msg.lParam as i32 });
            true
        };
        let mut session = None;
        tab(host.0, &mut session, local, a, 1);
        let s = session.as_mut().unwrap();
        s.show(host.0);
        assert!(move_to(s, a));
        assert!(!move_to(s, POINT { x: a.x + 1, y: a.y }));
        check(first);
        assert!(move_to(s, b));
        check(second);
        assert!(move_to(s, a));
        check(first);
        assert!(move_to(s, b));
        check(second);
        tab(host.0, &mut session, local, b, 1);
        check(second);
        tab(host.0, &mut session, local, a, -1);
        check(first);
        finish(host.0, &mut session, false);
        tab(host.0, &mut session, global, a, 1);
        session.as_mut().unwrap().show(host.0);
        let other = if first == main { b } else { a };
        session.as_mut().unwrap().follow_cursor(host.0, other);
        check(main);
        tab(host.0, &mut session, local, other, 1); // 松开 Win 后继续按 Tab。
        check(main);
        finish(host.0, &mut session, false);
        let follow_all = Profile { primary: false, ..global };
        tab(host.0, &mut session, follow_all, a, 1);
        let s = session.as_mut().unwrap();
        s.show(host.0);
        check(first);
        s.follow_cursor(host.0, b);
        check(second);
        finish(host.0, &mut session, false);
    }
}

#[test]
#[ignore = "使用临时窗口验证空屏上的隐藏、返回和松开 Alt"]
fn empty_screen_hides_the_panel_until_the_pointer_returns() {
    unsafe {
        SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let work = screens()[0];
        let display = MonitorFromRect(&work, MONITOR_DEFAULTTONULL);
        let point = POINT { x: work.left + 50, y: work.top + 50 };
        let _window = fixture(w!("窗口 A"), work, WS_EX_APPWINDOW);
        let host = fixture(w!("Empty Screen Test"), work, WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE);
        let empty = || Session::begin(Profile::DEFAULTS[0], display, Some(null_mut()), false).unwrap(); // 空句柄过滤掉所有窗口。
        let mut s = empty();
        s.show(host.0);
        s.step(host.0, 1);
        s.scroll(host.0, -120);
        assert_eq!(IsWindowVisible(host.0), 0);
        assert!(s.refresh_closed(host.0, GetForegroundWindow()));
        s.follow_cursor(host.0, point);
        assert_ne!(IsWindowVisible(host.0), 0);
        finish(host.0, &mut Some(s), false);
        let foreground = GetForegroundWindow();
        finish(host.0, &mut Some(empty()), true);
        assert_eq!(GetForegroundWindow(), foreground);
    }
}

#[test]
#[ignore = "短暂展示只含测试窗口的预览，供实窗检查"]
fn preview() {
    unsafe {
        SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        BufferedPaintInit();
        let mut cursor = POINT::default();
        assert_ne!(GetCursorPos(&mut cursor), 0);
        let (display, filter) = Profile::DEFAULTS[0].targets_at(cursor);
        let work = desktop::work_area(display).unwrap();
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
        let mut session = Session::begin(Profile::DEFAULTS[0], display, filter, false).unwrap();
        session.original = a.0;
        session.windows =
            Window::list(filter, a.0).into_iter().filter(|w| [a.0, b.0, c.0].contains(&w.hwnd)).collect();
        assert_eq!(session.windows.len(), 3);
        session.grid = Grid::new(work, GetDpiForWindow(host.0) as i32, 3, false);
        session.selected = 1;
        session.show(host.0);
        let card = session.grid.card(0);
        let dpi = GetDpiForWindow(host.0) as i32;
        let x = card.right - 22 * dpi / 96;
        let y = card.top + 20 * dpi / 96;
        let body = card.left + 50;
        let mut close = MSG::default();
        let take_close = |msg: &mut MSG| PeekMessageW(msg, a.0, WM_CLOSE, WM_CLOSE, PM_REMOVE) != 0;
        session.pointer(host.0, WM_LBUTTONDOWN, body, y);
        assert!(!session.pointer(host.0, WM_LBUTTONUP, x, y));
        session.pointer(host.0, WM_LBUTTONDOWN, x, y);
        assert!(!session.pointer(host.0, WM_LBUTTONUP, body, y));
        let middle = (card.top + card.bottom) / 2;
        session.pointer(host.0, WM_MBUTTONDOWN, body, middle);
        assert!(!session.pointer(host.0, WM_MBUTTONUP, 0, 0));
        session.pointer(host.0, WM_LBUTTONDOWN, x, y);
        assert!(!session.pointer(host.0, WM_MBUTTONUP, x, y));
        assert!(!take_close(&mut close));
        session.pointer(host.0, WM_MOUSEMOVE, x, y);
        let panel = session.preview.as_ref().unwrap();
        panel.paint(host.0, &session.grid, &session.windows, session.selected);
        DwmFlush();
        let dc = GetDC(host.0);
        let pixel = GetPixel(dc, x + 10 * dpi / 96, y);
        ReleaseDC(host.0, dc);
        assert_eq!(pixel, 0x1c2bc4);
        sleep(Duration::from_millis(950));
        for (down, up, cx, cy) in
            [(WM_LBUTTONDOWN, WM_LBUTTONUP, x, y), (WM_MBUTTONDOWN, WM_MBUTTONUP, body, middle)]
        {
            session.pointer(host.0, down, cx, cy);
            assert!(!take_close(&mut close));
            assert!(!session.pointer(host.0, up, cx, cy));
            assert!(take_close(&mut close));
            assert!(session.refresh_closed(host.0, a.0));
            assert_eq!(session.grid.page().len(), 3); // 应用忽略关闭请求时保留卡片。
        }
        let selected = session.windows[session.selected].hwnd;
        DispatchMessageW(&close);
        assert_eq!(IsWindow(a.0), 0);
        assert!(session.refresh_closed(host.0, selected));
        assert_eq!(session.grid.page().len(), 2);
        assert_eq!(session.windows[session.selected].hwnd, selected);
        assert!(IsWindow(b.0) != 0 && IsWindow(c.0) != 0);
        session.pointer(host.0, WM_LBUTTONDOWN, body, y);
        assert!(session.pointer(host.0, WM_LBUTTONUP, body, y));
        assert!(!session.refresh_closed(host.0, host.0));
        drop(session);
        BufferedPaintUnInit();
    }
}
