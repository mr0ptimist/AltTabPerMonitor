# 按屏切换窗口

让 Alt+Tab 只显示鼠标所在屏幕的窗口，按 Win+Alt+Tab 随时查看所有屏幕。支持实时缩略图和鼠标滚轮浏览。

**[下载 AltTabPerMonitor.exe（Windows x64）](https://github.com/mr0ptimist/AltTabPerMonitor/releases/latest/download/AltTabPerMonitor.exe)** · [版本说明与校验值](https://github.com/mr0ptimist/AltTabPerMonitor/releases/latest)

双击 EXE 后，程序默认请求管理员权限，以便向任务管理器等管理员窗口发送关闭请求。在 Windows 授权提示中选「是」即可运行，选「否」会取消本次启动。程序常驻系统托盘，无需安装 AHK、Windhawk 或 Rust 运行环境。开机自启默认关闭。

如需使用 ToolsPlay，把本仓库根目录添加到启动器的工具源，即可在 Personal 分组中找到「按屏切换窗口」。

| 操作 | 默认行为 |
| --- | --- |
| Alt+Tab | 在鼠标所在屏切换，只显示该屏窗口 |
| Win+Alt+Tab | 浮层显示在主屏，列出当前桌面所有屏幕的窗口 |
| 按住 Alt，继续按 Tab 或 Shift+Tab | 正向或反向循环，自动滚动到选中窗口 |
| 按住 Alt，把鼠标移到另一块屏幕 | 面板立即跟到新屏，并列出该屏的窗口，无需再按 Tab |
| 浮层出现后保持按住 Alt，滚动鼠标滚轮 | 一屏能放下时逐个切换，放不下时逐行滚动。向下看后面的窗口，向上返回 |
| 方向键 | 在缩略图之间移动选择 |
| 松开 Alt、按 Enter 或左键点击缩略图 | 激活选中的窗口 |
| 中键点击卡片任意位置，或左键点击卡片右上角的「×」 | 请求关闭该窗口。应用仍可提示保存或取消关闭 |
| Esc | 放弃本次切换 |
| Ctrl+Alt+Tab | 交给 Windows 处理 |

轻按直接切换。按住约 100 毫秒后显示预览。同屏移动鼠标不会改变选中项。跨屏时沿用首次触发的快捷键设置，选择「浮层固定在主屏」时面板留在主屏，窗口列表按所选范围更新。

如果焦点在另一屏，正向切换从鼠标所在屏最前面的窗口开始。目标屏没有可切换窗口时，面板暂时隐藏，松开 Alt 保留原焦点。继续按住 Alt 移回有窗口的屏幕，面板会重新出现。

无需把鼠标移到浮层上。逐行滚动时选中框尽量留在原位置，滚到首尾就停。松开 Alt 会切到选中的窗口，也可以直接点击缩略图。浮层关闭后，滚轮恢复原来的作用。

## 调整与退出

单击或右击托盘的显示器图标，可分别调整两组快捷键。

- 浮层可以跟随鼠标，也可以固定在主屏。
- 窗口可以只列鼠标所在屏、列出全部，或在鼠标位于主屏时列出全部，位于副屏时只列副屏。
- 勾选「开机自启」后，每次登录 Windows 时程序都会请求管理员权限。取消本次授权不会清除自启设置。再次点击菜单项可关闭自启。移动 EXE 后，请从新位置运行并重新勾选。
- 选择「暂停，使用系统切换器」可暂时恢复系统快捷键。选择「退出」会完全关闭程序。

快捷键偏好立即生效，保存到 EXE 同目录的 `AltTabPerMonitor.ini`。退出后删除该文件可重置快捷键偏好。自启设置由 Windows 单独保存，删除程序前请先取消勾选。请避免与其他接管 Alt+Tab 的工具同时运行。

计划中的改进见 [TODO · 登录自启时免重复确认管理员权限](_doc/TODO.md)。

## 与系统切换器的差异

行为参考 [Windhawk Alt+Tab per monitor](https://windhawk.net/mods/alt-tab-per-monitor)。这套浮层使用系统实时缩略图，全程不注入 Explorer，不挪动或隐藏其他屏幕的窗口。

列表按可见顶层窗口的堆叠顺序生成，过滤工具窗、隐藏窗口和被 DWM 隐藏的窗口。浏览器标签页、贴靠组和最近使用顺序可能与系统面板不同。跨屏窗口按占用面积较大的屏幕归类，最小化窗口按最小化前的位置归类。禁止预览的内容可能显示空白。Windows 的前台权限限制可能影响部分管理员窗口的切换。

## 从源码构建

更新本地源码后，双击 [BuildAndRun.bat](_bat/BuildAndRun.bat) 编译并启动。脚本只构建本地代码，不执行 Git 拉取。配套的 [Restart.ps1](_bat/Restart.ps1) 会请求管理员权限，更新本仓库的 EXE 并保留原有配置。编译失败或取消授权时，旧版继续运行。

看到「编译成功」和程序路径后，按任意键关闭命令窗口。AltTabPerMonitor 会继续在系统托盘运行。若更新失败，窗口会保留错误提示，方便排查。

在工具目录下使用 Rust stable（MSVC x64）、Visual Studio C++ 生成工具和 Windows SDK。

```powershell
cargo build --release --locked
cargo test --locked
cargo clippy --locked --all-targets -- -D warnings
```

构建产物位于 `_generate/target/release/AltTabPerMonitor.exe`。在双屏交互桌面运行 `cargo test --locked -- --ignored --test-threads=1` 可额外检查窗口过滤和浮层显示。测试只创建临时样例窗口，不发送全局快捷键。
