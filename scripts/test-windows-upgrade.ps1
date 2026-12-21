param(
    [Parameter(Mandatory)]
    [ValidateSet('native', 'mixed-baseline', 'mixed-recovery')]
    [string]$Scenario
)

$ErrorActionPreference = 'Stop'
$PSNativeCommandUseErrorActionPreference = $true
if ($env:GITHUB_ACTIONS -ne 'true' -or $env:RUNNER_ENVIRONMENT -ne 'github-hosted') {
    throw 'Run this test on a disposable GitHub-hosted Windows runner.'
}

$userBinary = Join-Path $env:LOCALAPPDATA 'Dicta\dicta.exe'
$legacyInstall = Join-Path $env:RUNNER_TEMP 'dicta-legacy-msi-install'
$machineBinary = Join-Path $legacyInstall 'dicta.exe'
$profile = Join-Path $env:LOCALAPPDATA 'com.dicta.app'
$db = Join-Path $profile 'dicta.db'
$log = Join-Path $profile 'logs\runtime.jsonl'
$bundle = Join-Path $env:RUNNER_TEMP 'dicta-upgrade'
$legacyProduct = '{443633C3-16B7-4858-BCA1-BC7986441AF3}'
$legacyRegistry = "HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\$legacyProduct"

foreach ($path in @($userBinary, $machineBinary, $profile, $bundle, $legacyRegistry)) {
    if (Test-Path -LiteralPath $path) { throw "Expected a fresh runner. Found $path." }
}
New-Item -ItemType Directory $bundle, $profile | Out-Null
Set-Content -LiteralPath (Join-Path $profile '.env') -Value 'OPENAI_API_KEY=upgrade-smoke-placeholder'

function Get-ReleaseAsset([string]$Version, [string]$Asset) {
    gh release download "v$Version" --repo $env:GITHUB_REPOSITORY --dir $bundle --pattern $Asset
    Join-Path $bundle $Asset
}

function Install-Package([string]$File, [string[]]$Arguments) {
    $installer = Start-Process -FilePath $File -ArgumentList $Arguments -WindowStyle Hidden -PassThru
    if (-not $installer.WaitForExit(90000)) { throw 'Installer still running after 90 seconds.' }
    if ($installer.ExitCode -ne 0) { throw "Installer exited with code $($installer.ExitCode)." }
}

function Get-InstalledVersion([string]$Path) {
    if (Test-Path -LiteralPath $Path) { (Get-Item -LiteralPath $Path).VersionInfo.ProductVersion }
}

function Get-StartupVersions {
    if (Test-Path -LiteralPath $log) {
        Get-Content -LiteralPath $log | ForEach-Object {
            $event = $_ | ConvertFrom-Json -ErrorAction SilentlyContinue
            if ($event.event -eq 'startup') { $event.metadata.version }
        }
    }
}

function Wait-For([string]$Description, [scriptblock]$Check, [int]$Seconds = 90) {
    $deadline = (Get-Date).AddSeconds($Seconds)
    do {
        if (& $Check) { return }
        Start-Sleep -Seconds 2
    } while ((Get-Date) -lt $deadline)
    throw "Timed out waiting for $Description."
}

$fromVersion = '0.5.11'
$toVersion = '0.5.12'
if ($Scenario -eq 'native') {
    $targetTag = gh release view --repo $env:GITHUB_REPOSITORY --json tagName --jq '.tagName'
    if ($targetTag -notmatch '^v[0-9]+\.[0-9]+\.[0-9]+$') { throw "Unexpected stable tag $targetTag." }
    $toVersion = $targetTag.Substring(1)
    if ([version]$toVersion -le [version]$fromVersion) { throw 'The signed release must be newer than the baseline.' }
}

$baseline = Get-ReleaseAsset $fromVersion "Dicta_${fromVersion}_x64-setup.exe"
if ($Scenario -ne 'native') {
    $msi = Get-ReleaseAsset '0.5.2' 'Dicta_0.5.2_x64_en-US.msi'
    $target = Get-ReleaseAsset $toVersion "Dicta_${toVersion}_x64-setup.exe"
}
Remove-Item -LiteralPath Env:GH_TOKEN -ErrorAction SilentlyContinue
if ($Scenario -ne 'native') {
    Install-Package 'msiexec.exe' @(
        '/i', ('"' + $msi + '"'), '/quiet', '/norestart', ('INSTALLDIR="' + $legacyInstall + '"')
    )
}
Install-Package $baseline @('/S', '/NS')
if ((Get-InstalledVersion $userBinary) -ne $fromVersion) { throw 'NSIS baseline was not installed for this user.' }

if ($Scenario -ne 'native') {
    $msiVersion = Get-InstalledVersion $machineBinary
    $nsisVersion = Get-InstalledVersion $userBinary
    $msiRegistered = Test-Path -LiteralPath $legacyRegistry
    if ($msiVersion -ne '0.5.2' -or $nsisVersion -ne $fromVersion -or -not $msiRegistered) {
        throw "Mixed installation not reproduced. MSI binary='$msiVersion', NSIS binary='$nsisVersion', MSI registered=$msiRegistered."
    }
}

if ($Scenario -eq 'mixed-baseline') {
    # Match the passive NSIS updater flags for the signed 0.5.12 payload.
    $installer = Start-Process -FilePath $target -ArgumentList @('/P', '/R', '/UPDATE') -WindowStyle Hidden -PassThru
    $pattern = '(?i)(?:^|\s)/[ix]\s*{0}' -f [regex]::Escape($legacyProduct)
    $script:uninstallerId = $null
    Wait-For 'the legacy MSI uninstall prompt' {
        $uninstaller = Get-CimInstance Win32_Process -Filter "Name = 'msiexec.exe'" |
            Where-Object { $_.CommandLine -match $pattern } | Select-Object -First 1
        if ($uninstaller) { $script:uninstallerId = $uninstaller.ProcessId; return $true }
    } 55
    Start-Sleep -Seconds 5
    if (-not (Get-Process -Id $script:uninstallerId -ErrorAction SilentlyContinue) -or
        $installer.HasExited -or (Get-InstalledVersion $userBinary) -ne $fromVersion) {
        throw 'The mixed-install detector found a process after the update had already finished.'
    }
    Write-Output 'Reproduced the stalled passive update with a legacy MSI uninstall waiting.'
    return
}

if ($Scenario -eq 'mixed-recovery') {
    $oldApp = Start-Process -FilePath $machineBinary -WindowStyle Hidden -PassThru
    try {
        Wait-For 'legacy startup and database' { (Test-Path -LiteralPath $db) -and ('0.5.2' -in (Get-StartupVersions)) } 45
    } finally {
        if (-not $oldApp.HasExited) { Stop-Process -Id $oldApp.Id; $oldApp.WaitForExit(5000) | Out-Null }
    }
    Install-Package $target @('/S', '/UPDATE', '/NS')
    if (-not (Test-Path -LiteralPath $legacyRegistry) -or (Get-InstalledVersion $machineBinary) -ne '0.5.2') {
        throw 'The recovery unexpectedly changed the legacy MSI installation.'
    }
    $null = Start-Process -FilePath $userBinary -WindowStyle Hidden -PassThru
} else {
    $null = Start-Process -FilePath $userBinary -WindowStyle Hidden -PassThru
    Wait-For 'baseline startup' { (Test-Path -LiteralPath $db) -and ($fromVersion -in (Get-StartupVersions)) } 45
}

Wait-For "Dicta $toVersion installed and initialized the original profile" {
    (Get-InstalledVersion $userBinary) -eq $toVersion -and
        (Test-Path -LiteralPath $db) -and ($toVersion -in (Get-StartupVersions))
} 180
$expectedPrevious = if ($Scenario -eq 'native') { $fromVersion } else { '0.5.2' }
if ($expectedPrevious -notin (Get-StartupVersions)) { throw 'Startup history from the original profile was lost.' }
Write-Output "Dicta $toVersion started and preserved the original profile ($Scenario)."
