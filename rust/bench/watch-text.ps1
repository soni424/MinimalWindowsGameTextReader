# Writes every change of the text in a running copy to a file, with the time: `watch-text.ps1 -Id <process id> -Out <file> -Seconds 30`
param([int]$Id, [string]$Out, [int]$Seconds = 30)
. "$PSScriptRoot\drive.ps1"
$app = Find-App $Id
$box = Get-Control $app 'Text'
$old = $null
$writer = New-Object IO.StreamWriter($Out, $false, (New-Object Text.UTF8Encoding($false)))
$writer.AutoFlush = $true
$end = (Get-Date).AddSeconds($Seconds)
while ((Get-Date) -lt $end) {
    try { $now = $box.GetCurrentPattern([System.Windows.Automation.ValuePattern]::Pattern).Current.Value } catch { break }
    if ($now -ne $old) { $writer.WriteLine(("{0:F3}`t{1}" -f ([DateTime]::UtcNow - [DateTime]'1970-01-01').TotalSeconds, ($now -replace "`n", ' '))); $old = $now }
    Start-Sleep -Milliseconds 20
}
$writer.Close()
