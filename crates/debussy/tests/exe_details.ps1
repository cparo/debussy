# Prints DEBUSSY_EXE's version details, and whether each size of its icon looks like the one in
# DEBUSSY_ICON, both as Windows gives them. For `windows_exe.rs`.
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Drawing
Add-Type @'
using System;
using System.Runtime.InteropServices;
public static class Icons {
    [DllImport("user32.dll", CharSet = CharSet.Unicode)]
    public static extern uint PrivateExtractIcons(
        string file, int index, int width, int height, IntPtr[] icons, uint[] ids, uint n, uint flags);
}
'@
$info = [Diagnostics.FileVersionInfo]::GetVersionInfo($env:DEBUSSY_EXE)
foreach ($name in 'FileDescription', 'ProductName', 'OriginalFilename', 'FileVersion',
    'ProductVersion', 'LegalCopyright') {
    "$name=$($info.$name)"
}
$parts = 'MajorPart', 'MinorPart', 'BuildPart', 'PrivatePart'
"numbers=$(($parts | ForEach-Object { $info."File$_" }) -join '.') $(
    ($parts | ForEach-Object { $info."Product$_" }) -join '.')"

# The picture of a file's first icon at one size, as text, or why there is none.
function Read-Icon($file, $size) {
    $icons = New-Object 'IntPtr[]' 1
    $found = [Icons]::PrivateExtractIcons($file, 0, $size, $size, $icons, (New-Object 'uint32[]' 1), 1, 0)
    if ($found -ne 1 -or $icons[0] -eq [IntPtr]::Zero) { throw "no icon of size $size in $file" }
    $picture = [Drawing.Icon]::FromHandle($icons[0]).ToBitmap()
    if ($picture.Width -ne $size) { throw "the icon of size $size in $file is $($picture.Width)" }
    $pixels = for ($y = 0; $y -lt $size; $y++) {
        for ($x = 0; $x -lt $size; $x++) { $picture.GetPixel($x, $y).ToArgb() }
    }
    if (@($pixels | Sort-Object -Unique).Count -lt 10) { throw "the icon of size $size in $file is blank" }
    $pixels -join ' '
}
foreach ($size in 16, 20, 24, 32, 40, 48, 64, 256) {
    $same = (Read-Icon $env:DEBUSSY_EXE $size) -ceq (Read-Icon $env:DEBUSSY_ICON $size)
    "icon $size=$(if ($same) { 'same' } else { 'different' })"
}
