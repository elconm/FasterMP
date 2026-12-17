[CmdletBinding()]
param(
    [Parameter(Mandatory)][string]$NeoRoot,
    [Parameter(Mandatory)][string]$SixmDll,
    [Parameter(Mandatory)][string]$LarpProfile,
    [string]$HostDll = ''
)
$ErrorActionPreference = 'Stop'
if (!$HostDll) {
    $packagedHost = Join-Path $PSScriptRoot '../sixm_host.dll'
    $HostDll = if (Test-Path -LiteralPath $packagedHost) { $packagedHost } else { Join-Path $PSScriptRoot '../../../target/release/sixm_host.dll' }
}
$root = (Resolve-Path -LiteralPath $NeoRoot).Path
$exe = Join-Path $root 'bin/larp.exe'
foreach ($file in @($exe,$SixmDll,$HostDll,$LarpProfile)) {
    if (!(Test-Path -LiteralPath $file -PathType Leaf)) { throw "Missing input: $file" }
}
# This package is tested against the exact unmodified NVIDIA Neo Test 5.
$expectedNeo = 'd6a570f5dd73f8eaddd2562553545c1f935adb84acf8ea041f0304e086da00f2'
if ((Get-FileHash -LiteralPath $exe -Algorithm SHA256).Hash.ToLowerInvariant() -ne $expectedNeo) {
    throw 'This installer requires the unmodified NVIDIA Neo Test 5 executable.'
}
$profile = Get-Content -LiteralPath $LarpProfile -Raw | ConvertFrom-Json
if (!(Test-Path -LiteralPath $profile.game -PathType Leaf)) { throw 'The game path in the existing profile is missing.' }
$mods = Join-Path $root 'mods'
$client = Join-Path $mods 'sixm'
$local = Join-Path $root 'Local'
$config = Join-Path $local 'larp/mods-data/sixm'
$data = Join-Path $root 'data'
$logs = Join-Path $root 'logs'
foreach ($dir in @($mods,$client,$config,$logs,(Join-Path $root 'cache'))) {
    $null = New-Item -ItemType Directory -Path $dir -Force
}
foreach ($dest in @((Join-Path $mods 'sixm_host.dll'),(Join-Path $client 'sixm.dll'))) {
    if (Test-Path -LiteralPath $dest) { Copy-Item -LiteralPath $dest -Destination ($dest+'.before-neo-bridge.bak') }
}
Copy-Item -LiteralPath $HostDll -Destination (Join-Path $mods 'sixm_host.dll') -Force
Copy-Item -LiteralPath $SixmDll -Destination (Join-Path $client 'sixm.dll') -Force
if (!(Test-Path -LiteralPath $data)) {
    if (!(Test-Path -LiteralPath $profile.data -PathType Container)) { throw 'Existing save data is missing.' }
    Copy-Item -LiteralPath $profile.data -Destination $data -Recurse
}
# F7 is Neo's first-person toggle. Keep the two menus on independent keys.
$keys = Join-Path $config 'keys.txt'
if (!(Test-Path -LiteralPath $keys)) { [IO.File]::WriteAllText($keys,"menu=HOME`nconsole=F8`n") }
$neoProfile = [ordered]@{game=$profile.game;local=$local;data=$data;cache=(Join-Path $root 'cache');mods=$client}
[IO.File]::WriteAllText((Join-Path $root 'sixm-neo-profile.json'),($neoProfile | ConvertTo-Json))
Copy-Item -LiteralPath (Join-Path $PSScriptRoot 'Play-SixM-Neo.ps1') -Destination $root -Force
Copy-Item -LiteralPath (Join-Path $PSScriptRoot 'Play FasterMP Neo.cmd') -Destination $root -Force
$sourceCommit = 'source available beside the development package'
$sourceRoot = Join-Path $PSScriptRoot '../../..'
if (Test-Path -LiteralPath (Join-Path $sourceRoot '.git')) { $sourceCommit = & git -C $sourceRoot rev-parse HEAD }
$record = [ordered]@{
    neo_sha256=(Get-FileHash -LiteralPath $exe -Algorithm SHA256).Hash.ToLowerInvariant()
    host_sha256=(Get-FileHash -LiteralPath (Join-Path $mods 'sixm_host.dll') -Algorithm SHA256).Hash.ToLowerInvariant()
    sixm_sha256=(Get-FileHash -LiteralPath (Join-Path $client 'sixm.dll') -Algorithm SHA256).Hash.ToLowerInvariant()
    api_version=4; source_commit=$sourceCommit
    runtime_validation='pending'; menu_key='Home'
}
[IO.File]::WriteAllText((Join-Path $root 'sixm-neo-install.json'),($record | ConvertTo-Json))
Write-Output "Installed the bridge in $mods. Neo's executable is unchanged. Use 'Play FasterMP Neo.cmd'."
