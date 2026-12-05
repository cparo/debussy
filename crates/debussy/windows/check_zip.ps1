# Checks the release zip at -Zip, made by `cargo xtask bundle --zip`: unpacks it into a new folder and
# runs the program there, as a user would. CI and the release workflow run this.
param([Parameter(Mandatory)][string]$Zip)
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.IO.Compression.FileSystem

$Zip = (Resolve-Path $Zip).ProviderPath
"{0}: {1:N0} bytes" -f (Split-Path $Zip -Leaf), (Get-Item $Zip).Length
$archive = [IO.Compression.ZipFile]::OpenRead($Zip)
$entries = $archive.Entries | ForEach-Object { "{0} ({1:N0} bytes)" -f $_.FullName, $_.Length }
$names = @($archive.Entries | ForEach-Object FullName | Where-Object { $_ -ne 'Debussy/' } | Sort-Object)
$archive.Dispose()
$entries
$expected = 'Debussy/debussy.exe', 'Debussy/LICENSE-APACHE', 'Debussy/LICENSE-MIT',
    'Debussy/THIRD-PARTY-NOTICES.txt'
if (Compare-Object $names $expected -CaseSensitive) { throw "the zip holds $($names -join ', ')" }

$wav = Join-Path $PSScriptRoot '..\..\engine_bridge\assets\clicks' -Resolve
$wav = Get-ChildItem $wav -Filter *.wav | Sort-Object Name | Select-Object -First 1
# Far from the build, and named as a folder may be.
$dir = New-Item -ItemType Directory (Join-Path ([IO.Path]::GetTempPath()) "D$([char]0xE9)bussy $([guid]::NewGuid())")
try {
    [IO.Compression.ZipFile]::ExtractToDirectory($Zip, $dir)
    $notices = [IO.File]::ReadAllText("$dir\Debussy\THIRD-PARTY-NOTICES.txt")
    foreach ($text in "`ncpal ", "`nclipboard-win ", 'Boost Software License - Version 1.0') {
        if (-not $notices.Contains($text)) { throw "the notices lack $($text.Trim())" }
    }
    if ($notices.Contains("`nobjc2 ")) { throw 'the notices are for macOS' }

    Copy-Item $wav.FullName "$dir\in.wav"
    $start = New-Object Diagnostics.ProcessStartInfo "$dir\Debussy\debussy.exe"
    $start.Arguments = 'Song.debussy --import in.wav --export out.wav'
    $start.WorkingDirectory = $dir
    $start.UseShellExecute = $false
    $start.RedirectStandardOutput = $true
    $start.RedirectStandardError = $true
    $run = [Diagnostics.Process]::Start($start)
    if (-not $run.WaitForExit(60000)) { $run.Kill(); throw 'it did not end' }
    $out = $run.StandardOutput.ReadToEnd()
    $errors = $run.StandardError.ReadToEnd()
    "it printed: $($out.Trim())"
    if ($run.ExitCode -ne 0 -or $errors) { throw "it ended with $($run.ExitCode): $errors" }
    if ($out -cne "exported out.wav`n") { throw 'that is not what it should print' }

    $bytes = [IO.File]::ReadAllBytes("$dir\out.wav")
    $kind = [Text.Encoding]::ASCII.GetString($bytes, 0, 4) + [Text.Encoding]::ASCII.GetString($bytes, 8, 4)
    $sound = @($bytes[100..($bytes.Length - 1)] | Where-Object { $_ -ne 0 }).Count
    "out.wav: $($bytes.Length) bytes, of which $sound are not zero"
    if ($kind -cne 'RIFFWAVE' -or $sound -lt 1000) { throw 'out.wav does not hold the sound' }
} finally {
    Remove-Item $dir -Recurse -Force
}
