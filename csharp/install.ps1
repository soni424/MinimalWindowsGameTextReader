param([string]$From, [string]$To = 'D:\Program Files\Game Text Reader')
$ErrorActionPreference = 'Stop'
# Default to the newest build.ps1 output.
if (!$From) {
    $latest = Get-ChildItem -LiteralPath (Join-Path $PSScriptRoot 'artifacts\release') -Directory | Sort-Object Name | Select-Object -Last 1
    if (!$latest) { throw 'No build found. Run build.ps1 first.' }
    $From = Join-Path $latest.FullName 'GameTextReader'
}
if (!(Test-Path -LiteralPath (Join-Path $From 'GameTextReader.exe'))) { throw "No GameTextReader.exe in $From" }
$exe = Join-Path $To 'GameTextReader.exe'
if (Get-Process GameTextReader -ErrorAction SilentlyContinue | Where-Object { $_.Path -eq $exe }) { throw 'Close Game Text Reader (including its tray icon) before updating.' }
# Mirror so files dropped from a newer build do not linger. Settings live in %LOCALAPPDATA%, not here.
robocopy $From $To /MIR /NFL /NDL /NJH /NP | Out-Null
if ($LASTEXITCODE -ge 8) { throw "Copy failed (robocopy exit $LASTEXITCODE)." }
$shell = New-Object -ComObject WScript.Shell
$link = $shell.CreateShortcut((Join-Path ([Environment]::GetFolderPath('Desktop')) 'Game Text Reader.lnk'))
$link.TargetPath = $exe; $link.WorkingDirectory = $To; $link.IconLocation = "$exe,0"; $link.Save()
Write-Output "Installed $From -> $To"
