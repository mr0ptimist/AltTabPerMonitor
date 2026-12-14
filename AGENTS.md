# AltTabPerMonitor

独立 Git 仓库，目标平台为 Windows x64。使用纯 Rust 调用 Win32 和 DWM。ToolsPlay 仅通过可选的 feature.json 发现程序，构建和运行不依赖启动器。

## 架构

```text
feature.json → _generate/target/release/AltTabPerMonitor.exe
_src/main.rs  消息循环，管理每次按住 Alt 的生命周期
  ├─ input.rs    独立键盘线程 → 只向主窗口投递切换操作
  ├─ desktop.rs  前台窗口与屏幕快照 → 候选集 → 激活
  ├─ panel.rs    候选集 → 布局、DWM 预览与点击命中
  └─ tray.rs     原生菜单 ↔ 两组快捷键的偏好
_tests/behavior.rs → 筛选、选择与布局的可观察行为
_tests/windows.rs → 临时窗口、跨屏移动与 DWM 预览
.cargo/config.toml → 生成目录和静态 CRT
系统输入回调不执行跨进程窗口查询或绘制。
主线程拥有窗口、菜单和预览句柄。
```

## 数据模型

```text
Profile = 浮层位置 + 窗口范围
快捷键 → Profile → (显示屏, 可选的过滤屏)
一次切换 = 首次按键时固定的窗口序列 + 当前索引
每个窗口保留 HWND、PID、标题，提交时重新验证
一页预览只在浮层可见时存在
```

## 扩展筛选规则

1. 先在 `_tests/behavior.rs` 区分鼠标、主屏和前台窗口不一致的情况。
2. 在 `desktop.rs` 调整目标屏幕或窗口资格，保持 UI 与判定分开。
3. 有新选项时同步托盘、配置兼容和 README。

## 易错点

- 用 MonitorFromWindow 判定跨屏和最小化窗口，不能用最小化坐标代替。
- 按键回调发生在异步键状态更新前。当前键取自事件，不能依赖轮询推断快速松键。
- 浮层不得取得焦点。不要通过隐藏、最小化其他应用或改写 Explorer 实现筛选。
- 真实键盘验证只针对专门创建的测试窗口，结束后退出测试实例。
