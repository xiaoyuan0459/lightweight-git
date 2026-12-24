# Check the actual WiX database and the NSIS wizard generated for this release.
param(
    [string]$ReleaseDir = (Join-Path $PSScriptRoot '..\target\release'),
    [string]$FrontendDir = (Join-Path $PSScriptRoot '..\dist')
)

$ErrorActionPreference = 'Stop'
$ReleaseDir = (Resolve-Path -LiteralPath $ReleaseDir).ProviderPath
# Tauri can interpret an absolute Windows frontendDist as a URL and ship an empty asset bundle.
$index = Get-Content -LiteralPath (Join-Path $FrontendDir 'index.html') -Raw
if ($index -notmatch '<script\s+[^>]*src="(/assets/[^"]+\.js)"') { throw 'Missing frontend entry module.' }
$entry = $Matches[1]
$binary = [Text.Encoding]::Latin1.GetString([IO.File]::ReadAllBytes((Join-Path $ReleaseDir 'lightweight-git.exe')))
if (!$binary.Contains($entry, [StringComparison]::Ordinal)) {
    throw 'The Windows executable does not embed the current frontend. Use a relative frontendDist.'
}
$binary = $null
$nsis = Get-ChildItem -LiteralPath (Join-Path $ReleaseDir 'bundle\nsis') -Filter '*-setup.exe' -File
$msi = Get-ChildItem -LiteralPath (Join-Path $ReleaseDir 'bundle\msi') -Filter '*.msi' -File
$wizard = Get-ChildItem -LiteralPath (Join-Path $ReleaseDir 'nsis') -Filter installer.nsi -File -Recurse
if (!$nsis -or !$msi -or !$wizard) { throw 'Expected the Windows NSIS and MSI artifacts and generated NSIS script.' }

foreach ($file in $wizard) {
    $source = Get-Content -LiteralPath $file.FullName -Raw
    $directory = $source.IndexOf('!insertmacro MUI_PAGE_DIRECTORY')
    $install = $source.IndexOf('!insertmacro MUI_PAGE_INSTFILES')
    if ($directory -lt 0 -or $directory -ge $install) { throw 'NSIS must show a destination page before installing.' }
    if ($source -notmatch '(?im)^\s*!include\b[^\r\n]*hooks\.nsh') {
        throw 'NSIS must include src-tauri/nsis/hooks.nsh.'
    }
}

$hooksPath = Join-Path $PSScriptRoot '..\src-tauri\nsis\hooks.nsh'
$hooksSource = Get-Content -LiteralPath $hooksPath -Raw
if ($hooksSource -notmatch 'NSIS_HOOK_POSTINSTALL' -or $hooksSource -notmatch 'NSIS_HOOK_POSTUNINSTALL' -or $hooksSource -notmatch '\$INSTDIR\\data') {
    throw 'NSIS hooks must define post-install and post-uninstall handlers for $INSTDIR\data.'
}

function Assert-InstallerRow($Database, [string]$Query) {
    $view = $Database.OpenView($Query)
    try {
        $view.Execute()
        if ($null -eq $view.Fetch()) { throw "Missing MSI directory selection behavior in $Query" }
    } finally {
        $view.Close()
    }
}

$installer = New-Object -ComObject WindowsInstaller.Installer
foreach ($package in $msi) {
    $db = $installer.OpenDatabase($package.FullName, 0)
    Assert-InstallerRow $db "SELECT Value FROM Property WHERE Property='WIXUI_INSTALLDIR' AND Value='INSTALLDIR'"
    Assert-InstallerRow $db "SELECT Control FROM Control WHERE Dialog_='InstallDirDlg' AND Type='PathEdit' AND Property='WIXUI_INSTALLDIR'"
    Assert-InstallerRow $db "SELECT Event FROM ControlEvent WHERE Dialog_='WelcomeDlg' AND Control_='Next' AND Argument='InstallDirDlg'"
    Assert-InstallerRow $db "SELECT Event FROM ControlEvent WHERE Dialog_='InstallDirDlg' AND Argument='BrowseDlg' AND Event='SpawnDialog'"
    Assert-InstallerRow $db "SELECT Event FROM ControlEvent WHERE Dialog_='InstallDirDlg' AND Event='SetTargetPath' AND Argument='[WIXUI_INSTALLDIR]'"
}
Write-Output 'Windows package verified: embedded UI, NSIS directory page, MSI folder editor, Browse and SetTargetPath.'
