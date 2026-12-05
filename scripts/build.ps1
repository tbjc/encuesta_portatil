param([switch]$SkipInstall)

$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot

Push-Location (Join-Path $root 'frontend')
try {
    if (-not $SkipInstall) {
        npm ci
    }
    npm run build
}
finally {
    Pop-Location
}

$browser = Join-Path $root 'frontend\dist\frontend\browser'
$webdist = Join-Path $root 'backend\webdist'
New-Item -ItemType Directory -Force -Path $webdist | Out-Null
Get-ChildItem $webdist -Force |
    Where-Object { $_.Name -ne 'README.md' } |
    Remove-Item -Recurse -Force
Copy-Item (Join-Path $browser '*') $webdist -Recurse

Push-Location (Join-Path $root 'backend')
try {
    cargo build --release
}
finally {
    Pop-Location
}

Write-Output "Ejecutable: backend\target\release\encuestas-server.exe"
