# Runs DEBUSSY_EXE in this console the ways a user does, then writes the console's text to
# screen.txt. For `command_line.rs`; needs a console window of its own.
$ErrorActionPreference = 'Stop'
Set-Location $env:DEBUSSY_DIR
try {
    Set-Content -Encoding ascii run.bat @'
@echo off
<nul set /p="from a batch file: "
"%DEBUSSY_EXE%" Song.debussy --export batch.wav
echo a batch file sees %errorlevel%
"%DEBUSSY_EXE%" Song.debussy --export redirected.wav > redirected.txt
'@
    cmd /c run.bat
    Write-Host -NoNewline 'from PowerShell: '
    foreach ($arguments in 'Song.debussy --export powershell.wav', '--bogus') {
        # In this console, as `Start-Process -NoNewWindow` does, which loses the exit code of a
        # program that ends at once.
        $start = New-Object Diagnostics.ProcessStartInfo $env:DEBUSSY_EXE, $arguments
        $start.UseShellExecute = $false
        $start.WorkingDirectory = $env:DEBUSSY_DIR
        $run = [Diagnostics.Process]::Start($start)
        if (-not $run.WaitForExit(60000)) { $run.Kill(); throw 'it did not end' }
        Write-Host "PowerShell sees $($run.ExitCode)"
    }
    $screen = $Host.UI.RawUI
    $all = New-Object Management.Automation.Host.Rectangle 0, 0, `
        ($screen.BufferSize.Width - 1), $screen.CursorPosition.Y
    $cells = $screen.GetBufferContents($all)
    $lines = for ($y = 0; $y -lt $cells.GetLength(0); $y++) {
        (-join (0..($cells.GetLength(1) - 1) | ForEach-Object { $cells[$y, $_].Character })).TrimEnd()
    }
    Set-Content -Encoding utf8 screen.txt $lines
} catch {
    Set-Content -Encoding utf8 screen.txt "the script failed: $_"
    exit 1
}
