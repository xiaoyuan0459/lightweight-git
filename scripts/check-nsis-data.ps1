# Execute only the two application macros. No real install, shortcuts or registry writes.
param([string]$MakeNsis = (Join-Path $env:LOCALAPPDATA 'tauri\NSIS\makensis.exe'))
$ErrorActionPreference = 'Stop'
if (!(Test-Path -LiteralPath $MakeNsis)) { $MakeNsis = (Get-Command makensis.exe).Source }
$parent = (Resolve-Path -LiteralPath ([IO.Path]::GetTempPath())).ProviderPath
$name = "lg-nsis-$([guid]::NewGuid().ToString('N'))"
$root = (New-Item -ItemType Directory -Path (Join-Path $parent $name)).FullName
try {
    Copy-Item -LiteralPath (Join-Path $PSScriptRoot '..\src-tauri\nsis\hooks.nsh') -Destination $root
    $fixture = Join-Path $root 'check.nsi'
    @'
Unicode true
RequestExecutionLevel user
SilentInstall silent
OutFile "check.exe"
!include LogicLib.nsh
!include FileFunc.nsh
!include "hooks.nsh"
Var DeleteAppDataCheckboxState
Var UpdateMode
Section
  StrCpy $INSTDIR "$EXEDIR\fixture"
  IfFileExists "$EXEDIR\cleanup" cleanup
  !insertmacro NSIS_HOOK_POSTINSTALL
  Goto done
cleanup:
  StrCpy $DeleteAppDataCheckboxState 1
  StrCpy $UpdateMode 0
  IfFileExists "$EXEDIR\keep" 0 +2
  StrCpy $DeleteAppDataCheckboxState 0
  IfFileExists "$EXEDIR\update" 0 +2
  StrCpy $UpdateMode 1
  !insertmacro NSIS_HOOK_POSTUNINSTALL
done:
SectionEnd
'@ | Set-Content -LiteralPath $fixture -Encoding utf8NoBOM
    & $MakeNsis /V2 $fixture
    if ($LASTEXITCODE -ne 0) { throw "Cannot compile NSIS data hooks ($LASTEXITCODE)" }
    $owned = 'state.sqlite3','state.sqlite3-wal','state.sqlite3-shm','credentials.vault','credentials.vault.lock',
        'diagnostics\Lightweight-Git-diagnostics-001.txt','webview\EBWebView\cache.bin'
    $other = 'unrelated.txt','diagnostics\notes.txt','webview\notes.txt'
    foreach ($mode in 'shared', 'keep', 'update', 'delete') {
        $dir = (New-Item -ItemType Directory -Path (Join-Path $root $mode)).FullName
        $exe = Join-Path $dir 'check.exe'
        Copy-Item -LiteralPath (Join-Path $root 'check.exe') -Destination $exe
        $data = Join-Path $dir 'fixture\data'
        New-Item -ItemType Directory -Path (Join-Path $dir 'fixture') | Out-Null
        if ($mode -eq 'shared') { New-Item -ItemType Directory -Path $data | Out-Null }
        foreach ($phase in 'install', 'cleanup') {
            if ($phase -eq 'cleanup') {
                New-Item -ItemType File -Path (Join-Path $dir 'cleanup'), (Join-Path $dir $mode) | Out-Null
                New-Item -ItemType Directory -Path (Join-Path $data 'diagnostics'), (Join-Path $data 'webview\EBWebView') | Out-Null
                foreach ($file in ($owned + $other)) {
                    Set-Content -LiteralPath (Join-Path $data $file) -Value 'sentinel'
                }
            }
            $process = Start-Process -FilePath $exe -WindowStyle Hidden -Wait -PassThru
            if ($process.ExitCode -ne 0) { throw "NSIS fixture failed ($phase, $mode)" }
        }
        foreach ($file in $other) {
            if ((Get-Content -LiteralPath (Join-Path $data $file)) -ne 'sentinel') { throw "Changed unrelated file $file ($mode)" }
        }
        foreach ($file in $owned) {
            if ((Test-Path -LiteralPath (Join-Path $data $file)) -ne ($mode -ne 'delete')) {
                throw "Unexpected cleanup of $file ($mode)"
            }
        }
    }
    Write-Output 'NSIS data hooks passed: shared folder, keep data, update, selective deletion.'
} finally {
    $target = (Resolve-Path -LiteralPath $root).ProviderPath
    if ($target -eq (Join-Path $parent $name)) { Remove-Item -LiteralPath $target -Force -Recurse }
}
