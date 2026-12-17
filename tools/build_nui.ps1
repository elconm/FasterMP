# Build the FasterMP server and the client DLL with its matching NUI host embedded.
[CmdletBinding()]
param([switch]$Offline, [switch]$DebugBuild)
$ErrorActionPreference = 'Stop'
$root = (Resolve-Path -LiteralPath (Join-Path $PSScriptRoot '..')).Path
$target = if ($env:CARGO_TARGET_DIR) { $env:CARGO_TARGET_DIR } else { (Join-Path $root 'target') }
$profile = if ($DebugBuild) { 'debug' } else { 'release' }
$cargoArgs = @('build', '--locked')
if ($Offline) { $cargoArgs += '--offline' }
if (!$DebugBuild) { $cargoArgs += '--release' }
$priorHost = $env:SIXM_NUI_HOST_EXE
$priorFreemode = $env:SIXM_FREEMODE_DLL
Push-Location $root
try {
    & cargo @cargoArgs -p sixm-nui-host
    if ($LASTEXITCODE) { throw "NUI host build failed ($LASTEXITCODE)" }
    $env:SIXM_NUI_HOST_EXE = (Resolve-Path -LiteralPath (Join-Path $target "$profile/sixm-nui-host.exe")).Path
    & cargo @cargoArgs -p larp-freemode
    if ($LASTEXITCODE) { throw "Free-roam mod build failed ($LASTEXITCODE)" }
    $env:SIXM_FREEMODE_DLL = (Resolve-Path -LiteralPath (Join-Path $target "$profile/larp_freemode.dll")).Path
    & cargo @cargoArgs -p sixm -p sixm-server --features sixm/nui-release
    if ($LASTEXITCODE) { throw "FasterMP build failed ($LASTEXITCODE)" }
    $dll = Get-Item -LiteralPath (Join-Path $target "$profile/sixm.dll")
    & python (Join-Path $root 'tools/verify_client_host.py') $dll.FullName $env:SIXM_HOST_DLL (Join-Path $root 'apps/sixm-launcher/host.sha256')
    if ($LASTEXITCODE) { throw 'Client helper verification failed.' }
    if ($dll.Length -le (Get-Item -LiteralPath $env:SIXM_NUI_HOST_EXE).Length) {
        throw 'FasterMP DLL does not contain the NUI helper'
    }
    "NUI-enabled client: $($dll.FullName)"
} finally {
    if ($null -ne $priorHost) { $env:SIXM_NUI_HOST_EXE = $priorHost }
    else { Remove-Item Env:SIXM_NUI_HOST_EXE -ErrorAction SilentlyContinue }
    if ($null -ne $priorFreemode) { $env:SIXM_FREEMODE_DLL = $priorFreemode }
    else { Remove-Item Env:SIXM_FREEMODE_DLL -ErrorAction SilentlyContinue }
    Pop-Location
}
