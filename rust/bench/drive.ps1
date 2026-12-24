# Works a running copy through Windows UI Automation, the interface screen readers use. Dot-source it, then:
#   $app = Find-App <process id>;  Press-Control $app 'Play';  Set-Text $app 'Text' 'Hello';  Show-Controls $app
Add-Type -AssemblyName UIAutomationClient, UIAutomationTypes
$A = [System.Windows.Automation.AutomationElement]
function Find-App([int]$Id, [string]$Title = 'Game Text Reader', [int]$Seconds = 10) {
    $both = New-Object System.Windows.Automation.AndCondition(
        (New-Object System.Windows.Automation.PropertyCondition($A::ProcessIdProperty, $Id)),
        (New-Object System.Windows.Automation.PropertyCondition($A::NameProperty, $Title)))
    $end = (Get-Date).AddSeconds($Seconds)
    do { $w = $A::RootElement.FindFirst('Children', $both); if ($w) { return $w }; Start-Sleep -Milliseconds 100 } while ((Get-Date) -lt $end)
    throw "No window '$Title' of process $Id"
}
function Get-Control($Window, [string]$Name, [int]$Seconds = 3) {
    $end = (Get-Date).AddSeconds($Seconds)
    do {
        $all = $Window.FindAll('Descendants', (New-Object System.Windows.Automation.PropertyCondition($A::NameProperty, $Name)))
        foreach ($c in $all) { if ($c.Current.ControlType.ProgrammaticName -ne 'ControlType.Text') { return $c } }
        Start-Sleep -Milliseconds 60
    } while ((Get-Date) -lt $end)
    throw "No control '$Name'"
}
function Press-Control($Window, [string]$Name) {
    $c = Get-Control $Window $Name
    foreach ($p in [System.Windows.Automation.InvokePattern], [System.Windows.Automation.TogglePattern], [System.Windows.Automation.SelectionItemPattern], [System.Windows.Automation.ExpandCollapsePattern]) {
        $o = $null
        if ($c.TryGetCurrentPattern($p::Pattern, [ref]$o)) {
            if ($o -is [System.Windows.Automation.InvokePattern]) { $o.Invoke() } elseif ($o -is [System.Windows.Automation.TogglePattern]) { $o.Toggle() } elseif ($o -is [System.Windows.Automation.SelectionItemPattern]) { $o.Select() } else { $o.Expand() }
            Start-Sleep -Milliseconds 120
            return
        }
    }
    throw "'$Name' cannot be pressed"
}
function Set-Text($Window, [string]$Name, [string]$Text) {
    (Get-Control $Window $Name).GetCurrentPattern([System.Windows.Automation.ValuePattern]::Pattern).SetValue($Text)
    Start-Sleep -Milliseconds 120
}
function Get-Text($Window, [string]$Name) { (Get-Control $Window $Name).GetCurrentPattern([System.Windows.Automation.ValuePattern]::Pattern).Current.Value }
function Set-Number($Window, [string]$Name, [double]$Value) {
    (Get-Control $Window $Name).GetCurrentPattern([System.Windows.Automation.RangeValuePattern]::Pattern).SetValue($Value)
    Start-Sleep -Milliseconds 120
}
function Show-Controls($Window) {
    foreach ($c in $Window.FindAll('Descendants', [System.Windows.Automation.Condition]::TrueCondition)) {
        $i = $c.Current
        '{0,-14} {1,-46} enabled={2} focus={3} {4}' -f $i.ControlType.ProgrammaticName.Substring(12), $i.Name, $i.IsEnabled, $i.IsKeyboardFocusable, $i.BoundingRectangle
    }
}
