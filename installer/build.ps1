param(
    [Parameter(Mandatory)] [string] $Version,
    [Parameter(Mandatory)] [string] $StudioExe,
    [Parameter(Mandatory)] [string] $Destination,
    [switch] $TestInstall,
    [string] $PreviousInstaller,
    [string] $PreviousVersion
)

$ErrorActionPreference = 'Stop'
if ($Version -notmatch '^\d+\.\d+\.\d+$') { throw "Invalid MSI version: $Version" }
if ($PreviousInstaller -and (!$TestInstall -or $PreviousVersion -notmatch '^\d+\.\d+\.\d+$' -or [version]$PreviousVersion -ge [version]$Version)) {
    throw 'A previous installer requires -TestInstall and a version lower than the MSI being built.'
}
$wixBin = if ($env:WIX) {
    Join-Path $env:WIX 'bin'
} else {
    Split-Path -Parent (Get-Command candle.exe -ErrorAction Stop).Source
}
$source = Join-Path $PSScriptRoot 'studio.wxs'
$icon = (Resolve-Path (Join-Path $PSScriptRoot '../assets/studio.ico')).Path
$exe = (Resolve-Path $StudioExe).Path
$output = New-Item -ItemType Directory -Force -Path $Destination
$work = Join-Path ([IO.Path]::GetTempPath()) ('gas-msi-' + [Guid]::NewGuid())
New-Item -ItemType Directory -Path $work | Out-Null

function Build-Msi([string] $ProductVersion, [string] $Path, [switch] $TestFailure) {
    $object = Join-Path $work "studio-$ProductVersion.wixobj"
    $defines = @("-dProductVersion=$ProductVersion", "-dStudioExe=$exe", "-dStudioIcon=$icon")
    if ($TestFailure) { $defines += '-dTestFailureAfterRemoval=1' }
    & (Join-Path $wixBin 'candle.exe') -nologo -arch x64 @defines -out $object $source
    if ($LASTEXITCODE -ne 0) { throw "candle.exe failed: $LASTEXITCODE" }
    & (Join-Path $wixBin 'light.exe') -nologo -spdb -ext WixUIExtension -out $Path $object
    if ($LASTEXITCODE -ne 0) { throw "light.exe failed: $LASTEXITCODE" }
}

function Run-Msi([string] $Action, [string] $Package, [string] $Ui = '/qn', [switch] $ExpectRollback) {
    $log = Join-Path $work ('msiexec-' + [Guid]::NewGuid() + '.log')
    $arguments = "$Action `"$Package`" $Ui /norestart /L*v `"$log`""
    $installer = Start-Process -FilePath "$env:SystemRoot/System32/msiexec.exe" -ArgumentList $arguments -Wait -PassThru
    if ($ExpectRollback) {
        $content = Get-Content -LiteralPath $log -Raw
        if ($installer.ExitCode -ne 1603 -or $content -notmatch 'RemoveExistingProducts\. Return value 1\.' -or $content -notmatch 'Synthetic Game Asset Studio upgrade failure after removal\.') {
            Get-Content -LiteralPath $log -Tail 120
            throw "The failed update did not reach the intended rollback. Exit code: $($installer.ExitCode)"
        }
    } elseif ($installer.ExitCode -ne 0) {
        Get-Content $log -Tail 100
        throw "msiexec $Action failed: $($installer.ExitCode)"
    }
}

function Run-InteractiveInstall([string] $Package, [string] $Folder, [switch] $DesktopShortcut) {
    $log = Join-Path $work ('interactive-' + [Guid]::NewGuid() + '.log')
    $options = @()
    if ($DesktopShortcut) { $options += '-DesktopShortcut' }
    & "$env:SystemRoot/System32/WindowsPowerShell/v1.0/powershell.exe" -NoLogo -NoProfile -NonInteractive -File (Join-Path $PSScriptRoot 'test-ui.ps1') -Package $Package -Log $log -InstallDirectory $Folder @options
    if ($LASTEXITCODE -ne 0) {
        if (Test-Path -LiteralPath $log) { Get-Content -LiteralPath $log -Tail 150 }
        throw "Interactive MSI install failed: $LASTEXITCODE"
    }
}

try {
    $name = "Game-Asset-Studio-$Version-Windows-x64.msi"
    $package = Join-Path $output.FullName $name
    Build-Msi $Version $package

    if ($TestInstall) {
        if ($PreviousInstaller) {
            $previous = (Resolve-Path -LiteralPath $PreviousInstaller).Path
        } else {
            $PreviousVersion = '0.0.1'
            $previous = Join-Path $work 'previous.msi'
            Build-Msi $PreviousVersion $previous
        }
        $defaultProgram = Join-Path $env:LOCALAPPDATA 'GameAssetStudioApp/Game-Asset-Studio.exe'
        $customFolder = Join-Path $work 'Studio in custom folder'
        $program = Join-Path $customFolder 'Game-Asset-Studio.exe'
        $shortcut = Join-Path ([Environment]::GetFolderPath('Programs')) 'Game Asset Studio.lnk'
        $desktop = Join-Path ([Environment]::GetFolderPath('DesktopDirectory')) 'Game Asset Studio.lnk'
        $registry = 'HKCU:\Software\GameAssetStudio\Installer'
        $data = Join-Path $env:LOCALAPPDATA 'GameAssetStudio'
        $marker = Join-Path $data 'msi-preserve-fixture.txt'
        if ((Test-Path $defaultProgram) -or (Test-Path $registry) -or (Test-Path $marker)) { throw 'Use a clean Windows test user.' }
        New-Item -ItemType Directory -Force -Path $data | Out-Null
        Set-Content -LiteralPath $marker -Value 'Keep the user library'
        try {
            Run-InteractiveInstall $package $customFolder
            if (!(Test-Path $program) -or (Test-Path $defaultProgram)) { throw 'Fresh install ignored the selected folder.' }
            if (Test-Path $desktop) { throw 'Unchecked desktop shortcut was created.' }
            Run-Msi '/x' $package
            if ((Test-Path $program) -or !(Test-Path $marker)) { throw 'Fresh uninstall removed the wrong files.' }

            Run-Msi '/i' $previous
            if (!(Test-Path $defaultProgram) -or !(Test-Path $shortcut)) { throw 'Previous MSI installation failed.' }
            if ((Get-ItemPropertyValue $registry 'Version') -ne $PreviousVersion) { throw 'Initial version is incorrect.' }
            Run-InteractiveInstall $package $customFolder -DesktopShortcut
            if (!(Test-Path $desktop)) { throw 'Selected desktop shortcut was not created.' }
            if ((Get-ItemPropertyValue $registry 'Version') -ne $Version) { throw 'Upgrade did not install the new version.' }
            if ((Test-Path $defaultProgram) -or !(Test-Path $program)) { throw 'Upgrade did not move the installed program.' }
            if ((Get-FileHash $program).Hash -ne (Get-FileHash $exe).Hash) { throw 'Installed EXE checksum differs.' }

            $current = [version]$Version
            $nextVersion = "$($current.Major).$($current.Minor).$($current.Build + 1)"
            $failedInstaller = Join-Path $work 'failed-update.msi'
            Build-Msi $nextVersion $failedInstaller -TestFailure
            Run-Msi '/i' $failedInstaller -ExpectRollback
            if ((Get-ItemPropertyValue $registry 'Version') -ne $Version -or !(Test-Path $program) -or !(Test-Path $shortcut)) {
                throw 'Rollback did not restore the previous installation and shortcut.'
            }
            if ((Get-FileHash $program).Hash -ne (Get-FileHash $exe).Hash -or (Get-Content $marker -Raw).Trim() -ne 'Keep the user library') {
                throw 'Rollback modified the program or library.'
            }
            Write-Output "Rollback restored $Version with the original program, shortcut and library marker."
            $nextInstaller = Join-Path $work 'next-update.msi'
            Build-Msi $nextVersion $nextInstaller
            Run-Msi '/i' $nextInstaller '/qb!'
            if ((Get-ItemPropertyValue $registry 'Version') -ne $nextVersion) { throw 'Basic UI update did not install the next version.' }
            if ((Get-ItemPropertyValue $registry 'InstallLocation').TrimEnd('\') -ne $customFolder) { throw 'Update lost the chosen installation folder.' }
            $shell = New-Object -ComObject WScript.Shell
            if ($shell.CreateShortcut($shortcut).TargetPath -ne $program -or !(Test-Path $program)) { throw 'Start menu shortcut points to the wrong installation folder.' }
            if (!(Test-Path $desktop) -or $shell.CreateShortcut($desktop).TargetPath -ne $program) { throw 'Update did not preserve the desktop shortcut.' }
            if ((Get-Content $marker -Raw).Trim() -ne 'Keep the user library') { throw 'Update modified user data.' }
            Run-Msi '/x' $nextInstaller
            if ((Test-Path $program) -or (Test-Path $shortcut) -or (Test-Path $desktop) -or !(Test-Path $marker)) { throw 'Uninstall removed the wrong files.' }
        } finally {
            Remove-Item -LiteralPath $marker -ErrorAction SilentlyContinue
        }
    }

    $hash = (Get-FileHash -LiteralPath $package -Algorithm SHA256).Hash.ToLowerInvariant()
    "$hash  $name" | Set-Content -Encoding ascii (Join-Path $output.FullName 'SHA256SUMS.txt')
} finally {
    Remove-Item -LiteralPath $work -Recurse -Force
}
