param(
    [Parameter(Mandatory)] [string] $Package,
    [Parameter(Mandatory)] [string] $Log,
    [Parameter(Mandatory)] [string] $InstallDirectory,
    [switch] $DesktopShortcut
)

$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName UIAutomationClient, UIAutomationTypes

function Find-SetupButton([string] $Name, [Diagnostics.Process] $Installer) {
    $windowName = [Windows.Automation.PropertyCondition]::new(
        [Windows.Automation.AutomationElement]::NameProperty, 'Game Asset Studio Setup'
    )
    $buttonName = [Windows.Automation.PropertyCondition]::new(
        [Windows.Automation.AutomationElement]::NameProperty, $Name
    )
    $root = [Windows.Automation.AutomationElement]::RootElement
    $deadline = [DateTime]::UtcNow.AddSeconds(40)
    do {
        $Installer.Refresh()
        if ($Installer.HasExited) { throw "Windows Installer exited early with code $($Installer.ExitCode)." }
        $windows = $root.FindAll([Windows.Automation.TreeScope]::Children, $windowName)
        foreach ($window in $windows) {
            $button = $window.FindFirst([Windows.Automation.TreeScope]::Descendants, $buttonName)
            if ($button -and $button.Current.IsEnabled) {
                return [pscustomobject]@{ Window = $window; Button = $button }
            }
        }
        Start-Sleep -Milliseconds 200
    } while ([DateTime]::UtcNow -lt $deadline)
    throw "The '$Name' button did not appear in Game Asset Studio Setup."
}

function Click-SetupButton($Button) {
    $label = $Button.Current.Name
    $Button.GetCurrentPattern([Windows.Automation.InvokePattern]::Pattern).Invoke()
    Write-Output "Clicked $label in Game Asset Studio Setup."
}

$arguments = "/i `"$Package`" /qf /norestart /L*v `"$Log`""
$installer = Start-Process -FilePath "$env:SystemRoot/System32/msiexec.exe" -ArgumentList $arguments -PassThru
try {
    Click-SetupButton (Find-SetupButton 'Browse...' $installer).Button
    $browse = Find-SetupButton 'OK' $installer
    $editType = [Windows.Automation.PropertyCondition]::new(
        [Windows.Automation.AutomationElement]::ControlTypeProperty, [Windows.Automation.ControlType]::Edit
    )
    $pathBox = $browse.Window.FindFirst([Windows.Automation.TreeScope]::Descendants, $editType)
    if (!$pathBox) { throw 'The folder browser has no path field.' }
    $pathBox.SetFocus()
    $pathBox.GetCurrentPattern([Windows.Automation.ValuePattern]::Pattern).SetValue($InstallDirectory)
    Click-SetupButton $browse.Button
    if ($DesktopShortcut) {
        $checkbox = (Find-SetupButton 'Create a desktop shortcut' $installer).Button
        $toggle = $checkbox.GetCurrentPattern([Windows.Automation.TogglePattern]::Pattern)
        if ($toggle.Current.ToggleState -ne [Windows.Automation.ToggleState]::On) {
            $toggle.Toggle()
        }
    }
    Click-SetupButton (Find-SetupButton 'Install' $installer).Button
    Click-SetupButton (Find-SetupButton 'Finish' $installer).Button
    if (!$installer.WaitForExit(30000)) { throw 'Windows Installer did not exit after Finish.' }
    if ($installer.ExitCode -ne 0) { throw "Installer returned $($installer.ExitCode)." }
} finally {
    if (!$installer.HasExited) { $installer.Kill() }
}
