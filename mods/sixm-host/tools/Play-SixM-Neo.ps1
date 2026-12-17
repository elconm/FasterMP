[CmdletBinding()]
param([switch]$CheckOnly)
$ErrorActionPreference = 'Stop'
$root = $PSScriptRoot
$p = Get-Content -LiteralPath (Join-Path $root 'sixm-neo-profile.json') -Raw | ConvertFrom-Json
$exe = Join-Path $root 'bin/larp.exe'
foreach ($file in @($exe,$p.game,(Join-Path $root 'mods/sixm_host.dll'),(Join-Path $p.mods 'sixm.dll'))) {
    if (!(Test-Path -LiteralPath $file -PathType Leaf)) { throw "Missing required file: $file" }
}
if ($CheckOnly) { Write-Output 'Neo executable, API bridge, FasterMP client and game paths are present.'; exit 0 }
if (Get-Process -Name larp -ErrorAction SilentlyContinue) { throw 'Close the current game before starting the separate Neo test.' }
$env:LOCALAPPDATA = $p.local
$env:LARP_GAME_EXE = $p.game
$env:LARP_GAME_DIR = Split-Path -LiteralPath $p.game
$env:LARP_DATA_DIR = $p.data
$env:LARP_CACHE_DIR = $p.cache
$env:LARP_MODS = $p.mods
$env:LARP_MODS_DIR = $p.mods
$env:LARP_LOG = 'info'
$env:LARP_NO_MODS = '0'
$env:LARP_NO_ADVISOR = '1'
$env:LARP_CONTROL = Join-Path $root 'logs/sixm-control.txt'
if (!(Test-Path -LiteralPath $env:LARP_CONTROL)) { [IO.File]::WriteAllText($env:LARP_CONTROL,'') }
# Neo Test 5 uses different cache keys/formats. Its cache stays under this
# installation; the regular FasterMP warm cache is never reused or altered.
$gameArgument = '"'+$p.game+'"'
$child = Start-Process -FilePath $exe -ArgumentList @('run',$gameArgument,'--execute') -WorkingDirectory $root -WindowStyle Hidden -RedirectStandardOutput (Join-Path $root 'logs/sixm-neo.out.log') -RedirectStandardError (Join-Path $root 'logs/sixm-neo.err.log') -PassThru
Write-Output "Neo started (PID $($child.Id)). Home: FasterMP browser; F8: console; F3: spawn menu."
