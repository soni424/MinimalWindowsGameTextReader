# Starts the program with its own settings, works through its views like an owner would, and closes it again.
# Nothing is audible, no shortcuts are registered and the owner's settings are not touched.
param([string]$Exe = "$PSScriptRoot\..\target\release\GameTextReader.exe", [string]$Pictures = "$PSScriptRoot\data\real")
$ErrorActionPreference = 'Stop'
. "$PSScriptRoot\drive.ps1"
$folder = Join-Path ([IO.Path]::GetTempPath()) "gtr-smoke-$PID"
New-Item -ItemType Directory -Force $folder, $Pictures | Out-Null
$settings = Join-Path $folder 'config.json'
$script:failed = 0
function Check([string]$What, [scriptblock]$Test) {
    try { $ok = & $Test; $why = '' } catch { $ok = $false; $why = " ($($_.Exception.Message))" }
    if ($ok) { "ok    $What" } else { "FAIL  $What$why"; $script:failed++ }
}
function Wait-Until([scriptblock]$Test, [int]$Seconds = 5) {
    $end = (Get-Date).AddSeconds($Seconds)
    do { if (& $Test) { return $true }; Start-Sleep -Milliseconds 50 } while ((Get-Date) -lt $end)
    $false
}
function Shows([string]$Text) {
    foreach ($c in $app.FindAll('Descendants', [System.Windows.Automation.Condition]::TrueCondition)) { if ($c.Current.Name -like "*$Text*") { return $true } }
    $false
}
function Save-Picture([string]$Name) { python "$PSScriptRoot\window.py" $p.Id (Join-Path $Pictures "$Name.png") | Out-Null }
$p = Start-Process $Exe -ArgumentList '--settings', "`"$settings`"", '--no-integrations', '--silent' -PassThru
try {
    $app = Find-App $p.Id
    Check 'voices are found' { Press-Control $app 'Voice & shortcuts'; Wait-Until { Shows 'voices installed' } }
    Check 'the voice list opens and offers voices' { Press-Control $app 'Voice'; Wait-Until { @($app.FindAll('Descendants', (New-Object System.Windows.Automation.PropertyCondition($A::ControlTypeProperty, [System.Windows.Automation.ControlType]::MenuItem)))).Count -gt 0 } }
    Save-Picture 'voices'
    Check 'the volume can be set' { Press-Control $app 'Settings'; Press-Control $app 'Voice & shortcuts'; Set-Number $app 'Volume' 40; Shows '40' }
    Check 'text can be entered' { Press-Control $app 'Reader'; Set-Text $app 'Text' "The old clock strikes nine. Nobody answers the door, so she waits outside. Then the lights go out."; Shows '98 characters' }
    Check 'reading starts' { Press-Control $app 'Play'; Wait-Until { Shows 'Sentence 1 of 3' } }
    Check 'the next sentence is reached' { Press-Control $app 'Next sentence (Alt+Right)'; Wait-Until { Shows 'Sentence 2 of 3' } }
    Save-Picture 'reading'
    Check 'reading can pause' { Press-Control $app 'Pause'; Wait-Until { Shows 'Paused' } }
    Check 'reading can stop' { Press-Control $app 'Stop reading and Auto-Read (Esc)'; Wait-Until { Shows 'Idle' } }
    Check 'formatted text is previewed' { Set-Text $app 'Text' "# Chapter one`n`nThe **gate** is *closed*.`n`n| Item | Cost |`n|---|---|`n| Lamp | 12 |"; Press-Control $app 'View: Preview'; Start-Sleep -Milliseconds 200; Save-Picture 'preview'; $true }
    Check 'the text can be cleared and restored' { Press-Control $app 'Clear the text'; $gone = Wait-Until { Shows 'Text cleared.' }; Press-Control $app 'Undo'; $gone -and (Wait-Until { Shows '81 characters' }) }
    Check 'a rule can be added' { Press-Control $app 'Corrections'; Press-Control $app 'New rule'; Set-Text $app 'When this is recognised' 'Kae1ith'; $true }
    Check 'both rule fields accept text' { Set-Text $app 'Show and read this' 'Kaelith'; Save-Picture 'rule'; Press-Control $app 'Save rule'; Wait-Until { Shows 'Kae1ith' } }
    Check 'a protected word can be added' { Set-Text $app 'New protected word' 'Xianzhou'; Press-Control $app 'Add'; Wait-Until { Shows 'Stop protecting Xianzhou' } }
    Check 'a profile can be added' { Press-Control $app 'Reader'; Press-Control $app 'Profile actions'; Press-Control $app ('New profile' + [char]0x2026); Set-Text $app 'Profile name' 'Second game'; Press-Control $app 'Create'; (Get-Text $app 'Profile') -eq 'Second game' }
    Check 'the theme can be changed' { Press-Control $app 'Settings'; Press-Control $app 'Appearance: Light'; Start-Sleep -Milliseconds 200; Save-Picture 'light'; Press-Control $app 'Appearance: Dark'; $true }
    Check 'the small player opens and closes' {
        Press-Control $app 'Small player on top of the game'
        $small = Find-App $p.Id 'Game Text Reader, small player' 3
        python "$PSScriptRoot\window.py" $p.Id (Join-Path $Pictures 'small.png') 'GameTextReader.Float' | Out-Null
        Press-Control $small 'Back to the full window'
        $script:app = Find-App $p.Id 'Game Text Reader' 3
        $true
    }
    Check 'the program closes when its window closes' { $app.GetCurrentPattern([System.Windows.Automation.WindowPattern]::Pattern).Close(); $p.WaitForExit(5000) }
    Check 'everything was saved' {
        $s = Get-Content $settings -Raw -Encoding UTF8 | ConvertFrom-Json
        $s.volume -eq 40 -and $s.theme -eq 'dark' -and @($s.capture_profiles).Count -eq 2 -and $s.ocr.replacements[0].replacement -eq 'Kaelith' -and $s.ocr.protected_words -contains 'Xianzhou'
    }
    Check 'it ended without an error' { $p.ExitCode -eq 0 }
} finally {
    if (-not $p.HasExited) { $p.Kill() } # only the copy started above
    Remove-Item -Recurse -Force $folder
}
"$script:failed failed"
exit $script:failed
