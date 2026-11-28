# QA helper: press a global hotkey, post a tray command, query the tray icon of the QA instance,
# or bring the ffplay test window (title OrbitMomentsTestWindow) to the front.
param([string]$Action, [int]$Arg = 0, [int]$Vk = 0x79)
Add-Type @"
using System; using System.Runtime.InteropServices;
public static class QA {
  [DllImport("user32.dll")] public static extern void keybd_event(byte vk, byte scan, uint flags, UIntPtr extra);
  [DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern IntPtr FindWindow(string cls, string title);
  [DllImport("user32.dll")] public static extern bool PostMessage(IntPtr h, uint msg, IntPtr w, IntPtr l);
  [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr h);
  [DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
  [DllImport("user32.dll")] public static extern void SwitchToThisWindow(IntPtr h, bool alt);
  [DllImport("user32.dll")] public static extern bool ShowWindow(IntPtr h, int cmd);
  [DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr h, IntPtr pid);
  [DllImport("kernel32.dll")] public static extern uint GetCurrentThreadId();
  [DllImport("user32.dll")] public static extern bool AttachThreadInput(uint a, uint b, bool attach);
  [DllImport("user32.dll")] public static extern bool BringWindowToTop(IntPtr h);
  [StructLayout(LayoutKind.Sequential)] public struct NOTIFYICONIDENTIFIER { public uint cbSize; public IntPtr hWnd; public uint uID; public Guid guidItem; }
  [StructLayout(LayoutKind.Sequential)] public struct RECT { public int l, t, r, b; }
  [DllImport("shell32.dll")] public static extern int Shell_NotifyIconGetRect(ref NOTIFYICONIDENTIFIER id, out RECT rc);
}
"@
$hwnd = [QA]::FindWindow("OrbitMomentsMessageWindow", [NullString]::Value)
switch ($Action) {
  "hotkey" {
    # $Arg = modifier bits (1 Alt, 2 Ctrl, 4 Shift), $Vk = key
    $mods = @(); if ($Arg -band 2) { $mods += 0x11 }; if ($Arg -band 1) { $mods += 0x12 }; if ($Arg -band 4) { $mods += 0x10 }
    foreach ($m in $mods) { [QA]::keybd_event([byte]$m,0,0,[UIntPtr]::Zero) }
    [QA]::keybd_event([byte]$Vk,0,0,[UIntPtr]::Zero); Start-Sleep -Milliseconds 60; [QA]::keybd_event([byte]$Vk,0,2,[UIntPtr]::Zero)
    [array]::Reverse($mods); foreach ($m in $mods) { [QA]::keybd_event([byte]$m,0,2,[UIntPtr]::Zero) }
    "sent" }
  "command" { [QA]::PostMessage($hwnd, 0x0111, [IntPtr]$Arg, [IntPtr]::Zero) | Out-Null; "posted $Arg" }
  "focus" {
    $w = [QA]::FindWindow([NullString]::Value, "OrbitMomentsTestWindow")
    if ($w -eq [IntPtr]::Zero) { "no-window"; break }
    [QA]::keybd_event(0x12,0,0,[UIntPtr]::Zero); [QA]::SetForegroundWindow($w) | Out-Null; [QA]::keybd_event(0x12,0,2,[UIntPtr]::Zero)
    Start-Sleep -Milliseconds 150
    if ([QA]::GetForegroundWindow() -ne $w) { [QA]::ShowWindow($w, 6) | Out-Null; [QA]::ShowWindow($w, 9) | Out-Null; [QA]::SwitchToThisWindow($w, $true) }
    Start-Sleep -Milliseconds 150
    if ([QA]::GetForegroundWindow() -ne $w) {
      # join the input queue of the current foreground thread, which may hand over the foreground
      $fg = [QA]::GetWindowThreadProcessId([QA]::GetForegroundWindow(), [IntPtr]::Zero); $me = [QA]::GetCurrentThreadId()
      [QA]::AttachThreadInput($me, $fg, $true) | Out-Null
      [QA]::BringWindowToTop($w) | Out-Null; [QA]::SetForegroundWindow($w) | Out-Null
      [QA]::AttachThreadInput($me, $fg, $false) | Out-Null
    }
    Start-Sleep -Milliseconds 300
    if ([QA]::GetForegroundWindow() -eq $w) { "focused" } else { "not-focused" } }
  "tray" { $id = New-Object QA+NOTIFYICONIDENTIFIER; $id.cbSize = [Runtime.InteropServices.Marshal]::SizeOf($id); $id.hWnd = $hwnd; $id.uID = 1; $rc = New-Object QA+RECT; $hr = [QA]::Shell_NotifyIconGetRect([ref]$id, [ref]$rc); "hwnd=$hwnd hr=$hr" }
}
