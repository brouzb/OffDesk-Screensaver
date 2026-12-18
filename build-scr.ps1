param(
    [string]$CertThumbprint = "",
    [string]$TimestampUrl = "http://timestamp.digicert.com"
)

$ErrorActionPreference = "Stop"

$cargoBin = Join-Path $env:USERPROFILE ".cargo\bin"
if (Test-Path $cargoBin) {
    $env:PATH = "$cargoBin;$env:PATH"
}

function Find-SignTool {
    $cmd = Get-Command "signtool.exe" -ErrorAction SilentlyContinue
    if ($cmd) { return $cmd.Source }

    $kitsBin = "C:\Program Files (x86)\Windows Kits\10\bin"
    if (Test-Path $kitsBin) {
        $found = Get-ChildItem -Path $kitsBin -Directory |
            Sort-Object Name -Descending |
            ForEach-Object { Join-Path $_.FullName "x64\signtool.exe" } |
            Where-Object { Test-Path $_ } |
            Select-Object -First 1
        if ($found) { return $found }
    }
    return $null
}

Push-Location $PSScriptRoot
try {
    cargo test --locked
    if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }

    cargo clippy --all-targets --locked -- -D warnings
    if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }

    cargo build --release --locked
    if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }

    $exePath = Join-Path $PSScriptRoot "target\release\offdesk.exe"
    $distDir = Join-Path $PSScriptRoot "dist"
    New-Item -ItemType Directory -Force -Path $distDir | Out-Null

    $scrPath = Join-Path $distDir "OffDesk.scr"
    Copy-Item -Path $exePath -Destination $scrPath -Force

    if (-not [string]::IsNullOrWhiteSpace($CertThumbprint)) {
        $signtool = Find-SignTool
        if (-not $signtool) {
            throw "signtool.exe not found in PATH or Windows 10/11 SDK."
        }
        & $signtool sign /fd SHA256 /sha1 $CertThumbprint /tr $TimestampUrl /td SHA256 $scrPath
        if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
        Write-Host "Signed: $scrPath" -ForegroundColor Cyan
    }

    $sizeKb = [Math]::Round((Get-Item $scrPath).Length / 1KB, 1)
    $sha = [System.Security.Cryptography.SHA256]::Create()
    try {
        $fs = [System.IO.File]::OpenRead($scrPath)
        try {
            $hash = ([System.BitConverter]::ToString($sha.ComputeHash($fs))).Replace("-", "")
        } finally {
            $fs.Dispose()
        }
    } finally {
        $sha.Dispose()
    }
    Set-Content -Path "$scrPath.sha256" -Value "$hash  OffDesk.scr" -Encoding Ascii

    Write-Host ""
    Write-Host "Built:  $scrPath ($sizeKb KB)" -ForegroundColor Green
    Write-Host "SHA256: $hash" -ForegroundColor Gray
    Write-Host "To test fullscreen:    & '$scrPath' /s"
    Write-Host "To open settings:      Start-Process '$($scrPath)' -Verb config"
    Write-Host "To install in Windows: Right-click '$scrPath' -> Install"
}
finally {
    Pop-Location
}