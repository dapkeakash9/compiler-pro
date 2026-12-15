$ErrorActionPreference = "Stop"

$sourceDir = Split-Path -Parent $MyInvocation.MyCommand.Path
$cpuiRoot = Split-Path -Parent $sourceDir
$v231Root = Join-Path (Split-Path -Parent $cpuiRoot) "Compiler Pro"

$cargoToml = Get-Content (Join-Path $sourceDir "Cargo.toml") -Raw
if ($cargoToml -match '(?m)^version\s*=\s*"([^"]+)"') {
    $version = $Matches[1]
} else {
    throw "Could not parse version from Cargo.toml"
}

$tag = "v$version"
Write-Host "Building Compiler Pro CPUI $tag..." -ForegroundColor Cyan

Push-Location $sourceDir
try {
    cargo test
    if ($LASTEXITCODE -ne 0) { throw "cargo test failed" }
    cargo build --release
    if ($LASTEXITCODE -ne 0) { throw "cargo build failed" }
} finally {
    Pop-Location
}

$releaseExe = Join-Path $sourceDir "target\release\CompilerPro-CPUI.exe"
$portableCpuiExe = Join-Path $cpuiRoot "CompilerPro-CPUI.exe"
$versionedExeName = "CompilerPro_v$version.exe"
$versionedExe = Join-Path $cpuiRoot $versionedExeName
$setupName = "CompilerPro-Setup_v$version.exe"
$setupPath = Join-Path $cpuiRoot $setupName

Copy-Item $releaseExe $portableCpuiExe -Force
Copy-Item $releaseExe $versionedExe -Force

$makensis = Join-Path $v231Root "source\tools\nsis-3.10\makensis.exe"
if (-not (Test-Path $makensis)) {
    throw "makensis.exe not found at $makensis"
}

$stageDir = Join-Path $env:TEMP "compiler_pro_cpui_stage_$version"
if (Test-Path $stageDir) { Remove-Item $stageDir -Recurse -Force }
New-Item -ItemType Directory -Path $stageDir | Out-Null
try {
    Copy-Item $releaseExe (Join-Path $stageDir "CompilerPro.exe") -Force
    Copy-Item (Join-Path $cpuiRoot "README.txt") (Join-Path $stageDir "README.txt") -Force
    Copy-Item (Join-Path $v231Root "projects") (Join-Path $stageDir "projects") -Recurse -Force
    Copy-Item (Join-Path $v231Root "compiler") (Join-Path $stageDir "compiler") -Recurse -Force

    & $makensis "/DAPP_VERSION=$version" "/DSTAGE_DIR=$stageDir" "/DOUT_FILE=$setupPath" (Join-Path $sourceDir "installer\CompilerPro.nsi")
    if ($LASTEXITCODE -ne 0) { throw "makensis failed" }
} finally {
    if (Test-Path $stageDir) { Remove-Item $stageDir -Recurse -Force }
}

$exeHash = (Get-FileHash $versionedExe -Algorithm SHA256).Hash.ToLower()
$setupHash = (Get-FileHash $setupPath -Algorithm SHA256).Hash.ToLower()

$manifest = [ordered]@{
    version = $version
    tag = $tag
    exe_url = "https://github.com/dapkeakash9/compiler-pro/releases/download/$tag/$versionedExeName"
    exe_sha256 = $exeHash
    setup_url = "https://github.com/dapkeakash9/compiler-pro/releases/download/$tag/$setupName"
    setup_sha256 = $setupHash
    notes = "Compiler Pro $tag (Native CPUI Edition) - Pure CPU-rendered C & C++ IDE (~25 MB RAM, zero WebView2) with Activity Bar File/Tools menus, Word Wrap, Subfolder Explorer, Recent Files, Error Jump, and bundled GCC/G++ 16.2.0 + GDB."
    release_url = "https://github.com/dapkeakash9/compiler-pro/releases/tag/$tag"
}

$json = $manifest | ConvertTo-Json -Depth 3
$versionJsonPath = Join-Path $cpuiRoot "version.json"
[System.IO.File]::WriteAllText($versionJsonPath, $json, (New-Object System.Text.UTF8Encoding $false))

Write-Host "Done:" -ForegroundColor Green
Write-Host "  CPUI EXE     : $portableCpuiExe"
Write-Host "  Versioned EXE: $versionedExe (SHA256: $exeHash)"
Write-Host "  Setup EXE    : $setupPath (SHA256: $setupHash)"
Write-Host "  Manifest     : $versionJsonPath"
