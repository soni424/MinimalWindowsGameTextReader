# Installs the newest build, or brings the earlier version back:
#   ./install.ps1                    installs into $To; an earlier version there is kept beside it
#   ./install.ps1 -To <folder>       installs somewhere else, next to the earlier version
#   ./install.ps1 -Restore           puts the kept earlier version back
# Settings are not in this folder and are not touched.
param([string]$To = 'D:\Program Files\Game Text Reader', [string]$From, [switch]$Restore, [switch]$NoShortcuts)
$ErrorActionPreference = 'Stop'
$exe = Join-Path $To 'GameTextReader.exe'
$kept = "$To (version 2)"
if (Get-Process GameTextReader -ErrorAction SilentlyContinue | Where-Object { $_.Path -and $_.Path.StartsWith("$To\", 'OrdinalIgnoreCase') }) {
    throw 'Game Text Reader is running. Quit it first: right-click its icon beside the clock and choose Quit.'
}
function Add-Shortcut([string]$Folder) {
    # Named like the folder, so that a copy installed elsewhere does not take over the shortcut of the first one.
    $link = (New-Object -ComObject WScript.Shell).CreateShortcut((Join-Path $Folder "$(Split-Path $To -Leaf).lnk"))
    $link.TargetPath = $exe; $link.WorkingDirectory = $To; $link.IconLocation = "$exe,0"; $link.Save()
}
if ($Restore) {
    if (!(Test-Path -LiteralPath $kept)) { throw "There is no kept version in $kept" }
    $set_aside = "$To (version 3)"
    if (Test-Path -LiteralPath $set_aside) { throw "Move $set_aside away first." }
    if (Test-Path -LiteralPath $To) { Rename-Item -LiteralPath $To $set_aside }
    Rename-Item -LiteralPath $kept $To
    Write-Output "The earlier version is back in $To. Version 3 was kept in $set_aside."
    return
}
if (!$From) {
    $latest = Get-ChildItem -LiteralPath (Join-Path $PSScriptRoot 'dist') -Directory -ErrorAction SilentlyContinue | Sort-Object Name | Select-Object -Last 1
    if (!$latest) { throw 'There is no build yet. Run build.ps1 first.' }
    $From = Join-Path $latest.FullName 'GameTextReader'
}
if (!(Test-Path -LiteralPath (Join-Path $From 'GameTextReader.exe'))) { throw "There is no GameTextReader.exe in $From" }
# The earlier version brought its own .NET runtime. It is moved aside as a whole, never mixed with this one.
if (Test-Path -LiteralPath (Join-Path $To 'coreclr.dll')) {
    if (Test-Path -LiteralPath $kept) { throw "$kept already exists. Move it away first, so that nothing is overwritten." }
    Rename-Item -LiteralPath $To $kept
    Write-Output "The earlier version was kept in $kept"
}
New-Item -ItemType Directory -Force $To | Out-Null
Copy-Item -Path (Join-Path $From '*') -Destination $To -Recurse -Force
if (!$NoShortcuts) {
    Add-Shortcut ([Environment]::GetFolderPath('Desktop'))
    Add-Shortcut ([Environment]::GetFolderPath('Programs'))
}
Write-Output "Installed in $To"
