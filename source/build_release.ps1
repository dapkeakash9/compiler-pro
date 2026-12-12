$ErrorActionPreference = "Stop"

$sourceDir = Split-Path -Parent $MyInvocation.MyCommand.Path
$rootDir = Split-Path -Parent $sourceDir

$cargoToml = Get-Content (Join-Path $sourceDir "Cargo.toml") -Raw
if ($cargoToml -match '(?m)^version\s*=\s*"([^"]+)"') {
    $version = $Matches[1]
} else {
    throw "Could not parse version from Cargo.toml"
}

$tag = "v$version"
Write-Host "Building Compiler Pro $tag..." -ForegroundColor Cyan

Push-Location $sourceDir
try {
    cargo build --release
    if ($LASTEXITCODE -ne 0) { throw "cargo build failed" }
} finally {
    Pop-Location
}

$releaseExe = Join-Path $sourceDir "target\release\CompilerPro.exe"
$portableExe = Join-Path $rootDir "CompilerPro.exe"
$versionedExeName = "CompilerPro_v$version.exe"
$versionedExe = Join-Path $rootDir $versionedExeName
$setupName = "CompilerPro-Setup_v$version.exe"
$setupPath = Join-Path $rootDir $setupName

Copy-Item $releaseExe $portableExe -Force
Copy-Item $releaseExe $versionedExe -Force

$makensis = Join-Path $sourceDir "tools\nsis-3.10\makensis.exe"
& $makensis "/DAPP_VERSION=$version" (Join-Path $sourceDir "installer\CompilerPro.nsi")
if ($LASTEXITCODE -ne 0) { throw "makensis failed" }

$exeHash = (Get-FileHash $versionedExe -Algorithm SHA256).Hash.ToLower()
$setupHash = (Get-FileHash $setupPath -Algorithm SHA256).Hash.ToLower()

$manifest = [ordered]@{
    version = $version
    tag = $tag
    exe_url = "https://github.com/dapkeakash9/compiler-pro/releases/download/$tag/$versionedExeName"
    exe_sha256 = $exeHash
    setup_url = "https://github.com/dapkeakash9/compiler-pro/releases/download/$tag/$setupName"
    setup_sha256 = $setupHash
    notes = "Compiler Pro $tag - Portable Windows C & C++ IDE with bundled GCC/G++ 16.2.0 and SHA-256 verified GitHub Releases auto-updater."
    release_url = "https://github.com/dapkeakash9/compiler-pro/releases/tag/$tag"
}

$json = $manifest | ConvertTo-Json -Depth 3
$versionJsonPath = Join-Path $rootDir "version.json"
[System.IO.File]::WriteAllText($versionJsonPath, $json, (New-Object System.Text.UTF8Encoding $false))

Write-Host "Done:" -ForegroundColor Green
Write-Host "  Portable EXE : $portableExe"
Write-Host "  Versioned EXE: $versionedExe (SHA256: $exeHash)"
Write-Host "  Setup EXE    : $setupPath (SHA256: $setupHash)"
Write-Host "  Manifest     : $versionJsonPath"
