$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
$source = Join-Path $root '_generate\build\release\AltTabPerMonitor.exe'
$exe = Join-Path $root '_generate\target\release\AltTabPerMonitor.exe'
$backup = Join-Path $root '_generate\AltTabPerMonitor.previous.exe'
$identity = [Security.Principal.WindowsIdentity]::GetCurrent()
if (-not ([Security.Principal.WindowsPrincipal]$identity).IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)) {
    $worker = Start-Process -FilePath "$PSHOME\powershell.exe" -Verb RunAs -WindowStyle Hidden -PassThru -ArgumentList @(
        '-NoProfile', '-File', ('"{0}"' -f $PSCommandPath)
    )
    $worker.WaitForExit()
    exit $worker.ExitCode
}

Add-Type -TypeDefinition @'
using System;
using System.Runtime.InteropServices;
public static class SwitcherWindow {
    [DllImport("user32.dll", CharSet=CharSet.Unicode)]
    public static extern IntPtr FindWindow(string windowClass, IntPtr title);
    [DllImport("user32.dll")]
    public static extern uint GetWindowThreadProcessId(IntPtr hwnd, out int processId);
    [DllImport("user32.dll", CharSet=CharSet.Unicode)]
    public static extern bool PostMessage(IntPtr hwnd, uint msg, IntPtr wp, IntPtr lp);
}
'@

function Get-SwitcherInstance {
    $handle = [SwitcherWindow]::FindWindow('ToolsPlay.AltTabPerMonitor', [IntPtr]::Zero)
    if ($handle -eq [IntPtr]::Zero) { return }
    $owner = 0
    [void][SwitcherWindow]::GetWindowThreadProcessId($handle, [ref]$owner)
    $process = Get-Process -Id $owner
    if ($process.Path -ne $exe) { throw '正在运行其他位置的副本，请从托盘退出后重试。' }
    return [pscustomobject]@{ Handle = $handle; Process = $process }
}

$changed = $false
$stopped = $false
try {
    $hash = (Get-FileHash -LiteralPath $source).Hash
    $old = Get-SwitcherInstance
    if (-not $old -and (Get-Process -Name AltTabPerMonitor -ErrorAction SilentlyContinue | Where-Object { $_.Path -eq $exe })) {
        throw '检测到程序进程，但无法确认托盘窗口。请从托盘退出后重试。'
    }
    $exists = Test-Path -LiteralPath $exe
    $update = -not $exists -or (Get-FileHash -LiteralPath $exe).Hash -ne $hash
    if ($old -and -not $update) { exit 0 }
    if ($update) {
        [void][IO.Directory]::CreateDirectory((Split-Path -Parent $exe))
        Copy-Item -LiteralPath $source -Destination "$exe.new" -Force
        if ((Get-FileHash -LiteralPath "$exe.new").Hash -ne $hash) { throw '编译文件发生变化，请重新编译。' }
    }
    if ($old) {
        if (-not [SwitcherWindow]::PostMessage($old.Handle, 0x10, [IntPtr]::Zero, [IntPtr]::Zero) -or -not $old.Process.WaitForExit(5000)) {
            throw '旧版未能正常退出，请从托盘退出后重试。'
        }
        $stopped = $true
    }
    if ($update) {
        if ($exists) {
            [IO.File]::Replace("$exe.new", $exe, $backup)
        } else {
            [IO.File]::Move("$exe.new", $exe)
        }
        $changed = $true
    }
    $app = Start-Process -FilePath $exe -WorkingDirectory $root -WindowStyle Hidden -PassThru
    for ($i = 0; $i -lt 50 -and -not $app.HasExited; $i++) {
        Start-Sleep -Milliseconds 100
        if ((Get-SwitcherInstance).Process.Id -eq $app.Id) { exit 0 }
    }
    throw '新版未能正常启动。'
} catch {
    $reason = $_.Exception.Message
    if ($changed -and $exists -and (-not $app -or $app.HasExited)) {
        [IO.File]::Replace($backup, $exe, "$exe.failed")
    }
    if ($stopped -and (-not $app -or $app.HasExited)) {
        Start-Process -FilePath $exe -WorkingDirectory $root -WindowStyle Hidden
    }
    Add-Type -AssemblyName System.Windows.Forms
    [void][System.Windows.Forms.MessageBox]::Show($reason, 'AltTabPerMonitor 更新失败')
    exit 1
}
