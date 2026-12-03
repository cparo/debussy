# Waits for the window titled Debussy of process DEBUSSY_PID, or of any debussy, pictures it, checks that it is more than a
# blank, and closes it as its close button would. Writes what it saw to seen.txt in DEBUSSY_DIR.
# For `window.rs`.
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Drawing
Add-Type @'
using System;
using System.Runtime.InteropServices;
using System.Text;
public static class Native {
    [StructLayout(LayoutKind.Sequential)]
    public struct Rect { public int Left, Top, Right, Bottom; }
    [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr w, out Rect r);
    [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr w);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)]
    public static extern int GetClassName(IntPtr w, StringBuilder name, int length);
    [DllImport("kernel32.dll")] public static extern uint GetConsoleProcessList(uint[] ids, uint n);
}
'@
$limit = (Get-Date).AddSeconds(60)
do {
    Start-Sleep -Milliseconds 200
    if ((Get-Date) -gt $limit) { throw 'no window opened' }
    $process = if ($env:DEBUSSY_PID) { Get-Process -Id $env:DEBUSSY_PID } else {
        Get-Process debussy -ErrorAction SilentlyContinue | Select-Object -First 1
    }
} while ($process.MainWindowTitle -ne 'Debussy')
$window = $process.MainWindowHandle
# Time to draw, which software rendering in a debug build takes.
Start-Sleep -Seconds 5
$null = [Native]::SetForegroundWindow($window)
Start-Sleep -Seconds 1
$process.Refresh()
if ($process.HasExited) { throw 'it ended by itself' }

$class = New-Object Text.StringBuilder 100
$null = [Native]::GetClassName($window, $class, 100)
$rect = New-Object Native+Rect
$null = [Native]::GetWindowRect($window, [ref]$rect)
$width = $rect.Right - $rect.Left
$height = $rect.Bottom - $rect.Top
$picture = New-Object Drawing.Bitmap $width, $height
[Drawing.Graphics]::FromImage($picture).CopyFromScreen($rect.Left, $rect.Top, 0, 0, $picture.Size)
$picture.Save((Join-Path $env:DEBUSSY_DIR "$env:DEBUSSY_PICTURE.png"))
# Inside the frame, a row and a column at a time is plenty.
$colours = @{}
for ($x = 20; $x -lt $width - 20; $x += 3) {
    for ($y = 50; $y -lt $height - 20; $y += 3) { $colours[$picture.GetPixel($x, $y).ToArgb()] = 1 }
}
$ids = New-Object 'uint32[]' 64
$count = [Native]::GetConsoleProcessList($ids, 64)
$shares = @($ids[0..([Math]::Max($count, 1) - 1)]) -contains [uint32]$process.Id
Set-Content -Encoding ascii (Join-Path $env:DEBUSSY_DIR 'seen.txt') @(
    "title=$($process.MainWindowTitle)", "class=$class", "size=${width}x$height",
    "colours=$($colours.Count)", "responding=$($process.Responding)", "console=$shares")
$null = $process.CloseMainWindow()
