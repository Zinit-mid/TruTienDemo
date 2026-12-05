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

function Build-Msi([string] $ProductVersion, [string] $Path) {
    $object = Join-Path $work "studio-$ProductVersion.wixobj"
    & (Join-Path $wixBin 'candle.exe') -nologo -arch x64 "-dProductVersion=$ProductVersion" "-dStudioExe=$exe" "-dStudioIcon=$icon" -out $object $source
    if ($LASTEXITCODE -ne 0) { throw "candle.exe failed: $LASTEXITCODE" }
    & (Join-Path $wixBin 'light.exe') -nologo -spdb -out $Path $object
    if ($LASTEXITCODE -ne 0) { throw "light.exe failed: $LASTEXITCODE" }
}

function Run-Msi([string] $Action, [string] $Package) {
    $log = Join-Path $work ('msiexec-' + [Guid]::NewGuid() + '.log')
    $arguments = "$Action `"$Package`" /qn /norestart /L*v `"$log`""
    $installer = Start-Process -FilePath "$env:SystemRoot/System32/msiexec.exe" -ArgumentList $arguments -Wait -PassThru
    if ($installer.ExitCode -ne 0) {
        Get-Content $log -Tail 100
        throw "msiexec $Action failed: $($installer.ExitCode)"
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
        $program = Join-Path $env:LOCALAPPDATA 'GameAssetStudioApp/Game-Asset-Studio.exe'
        $shortcut = Join-Path ([Environment]::GetFolderPath('Programs')) 'Game Asset Studio.lnk'
        $registry = 'HKCU:\Software\GameAssetStudio\Installer'
        $data = Join-Path $env:LOCALAPPDATA 'GameAssetStudio'
        $marker = Join-Path $data 'msi-preserve-fixture.txt'
        if ((Test-Path $program) -or (Test-Path $registry) -or (Test-Path $marker)) { throw 'Use a clean Windows test user.' }
        New-Item -ItemType Directory -Force -Path $data | Out-Null
        Set-Content -LiteralPath $marker -Value 'Keep the user library'
        try {
            Run-Msi '/i' $previous
            if (!(Test-Path $program) -or !(Test-Path $shortcut)) { throw 'Initial MSI installation failed.' }
            if ((Get-ItemPropertyValue $registry 'Version') -ne $PreviousVersion) { throw 'Initial version is incorrect.' }
            Run-Msi '/i' $package
            if ((Get-ItemPropertyValue $registry 'Version') -ne $Version) { throw 'Upgrade did not install the new version.' }
            if ((Get-FileHash $program).Hash -ne (Get-FileHash $exe).Hash) { throw 'Installed EXE checksum differs.' }
            if ((Get-Content $marker -Raw).Trim() -ne 'Keep the user library') { throw 'Upgrade modified user data.' }
            Run-Msi '/x' $package
            if ((Test-Path $program) -or (Test-Path $shortcut) -or !(Test-Path $marker)) { throw 'Uninstall removed the wrong files.' }
        } finally {
            Remove-Item -LiteralPath $marker -ErrorAction SilentlyContinue
        }
    }

    $hash = (Get-FileHash -LiteralPath $package -Algorithm SHA256).Hash.ToLowerInvariant()
    "$hash  $name" | Set-Content -Encoding ascii (Join-Path $output.FullName 'SHA256SUMS.txt')
} finally {
    Remove-Item -LiteralPath $work -Recurse -Force
}
