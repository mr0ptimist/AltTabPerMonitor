@echo off
chcp 65001 >nul
setlocal EnableExtensions DisableDelayedExpansion
pushd "%~dp0.." || (
    echo 无法进入项目目录，请检查脚本位置。
    pause
    exit /b 1
)
where.exe cargo.exe >nul 2>&1 && goto build
for %%D in ("..\..\..\ClaudeProjects\ToolsPlay\ToolLauncherRust\_generate\toolchain") do set "RUST_ROOT=%%~fD"
if not exist "%RUST_ROOT%\cargo\bin\cargo.exe" (
    echo 未找到 Cargo。请安装 Rust stable MSVC x64 和 Visual Studio C++ 生成工具。
    goto failed
)
set "CARGO_HOME=%RUST_ROOT%\cargo"
set "RUSTUP_HOME=%RUST_ROOT%\rustup"
set "PATH=%CARGO_HOME%\bin;%PATH%"

:build
echo [1/2] 正在编译本地源码...
cargo.exe build --release --locked --target-dir "_generate\build"
if not "%errorlevel%"=="0" goto failed
echo [2/2] 正在更新并启动 AltTabPerMonitor，请确认 Windows 管理员授权。
powershell.exe -NoLogo -NoProfile -File "%~dp0Restart.ps1"
if not "%errorlevel%"=="0" goto failed
echo(
echo 【编译成功】AltTabPerMonitor 正在后台运行。
echo 程序位置 "%CD%\_generate\target\release\AltTabPerMonitor.exe"
echo(
echo 按任意键关闭此窗口，程序会继续在托盘运行。
pause >nul
popd
exit /b 0

:failed
echo 更新未完成，请检查上面的提示。
popd
pause
exit /b 1
