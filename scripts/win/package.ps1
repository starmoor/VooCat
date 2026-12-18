[Console]::OutputEncoding = [Text.Encoding]::UTF8
$ErrorActionPreference = 'Stop'

# Native Windows portable packager. ASCII only so Windows PowerShell reads it safely on any code page.
$root = (Resolve-Path (Join-Path $PSScriptRoot '..\..')).Path
Set-Location $root

if (-not (Test-Path (Join-Path $root 'README.md'))) {
  throw 'Missing README.md'
}

$cargoToml = Get-Content (Join-Path $root 'Cargo.toml') -Raw -Encoding UTF8
if ($cargoToml -notmatch '(?ms)^\[workspace\.package\].*?^\s*version\s*=\s*"([^"]+)"') {
  throw 'Cannot read workspace.package version from Cargo.toml'
}
$ver = $Matches[1]

if (-not (Get-Command cargo -ErrorAction SilentlyContinue)) {
  throw 'cargo not found in PATH. Install Rust (https://rustup.rs) and retry.'
}

Write-Host "Building VooCat $ver (release)..."
$buildFailed = $false
try {
  cargo build --release -p voocat
  if ($LASTEXITCODE -ne 0) {
    $buildFailed = $true
  }
} catch {
  $buildFailed = $true
  Write-Host $_.Exception.Message -ForegroundColor Red
}
if ($buildFailed) {
  Write-Host 'Build failed. If Windows resource compilation failed (rc.exe / llvm-rc missing):' -ForegroundColor Yellow
  Write-Host '  1. Install Windows 10/11 SDK (provides rc.exe) via Visual Studio Installer, or' -ForegroundColor Yellow
  Write-Host '  2. Set the RC environment variable to the full path of rc.exe or llvm-rc, or' -ForegroundColor Yellow
  Write-Host '  3. Switch to the x86_64-pc-windows-gnu target (with x86_64-w64-mingw32-windres).' -ForegroundColor Yellow
  $exitCode = if ($LASTEXITCODE) { $LASTEXITCODE } else { 1 }
  throw "cargo build failed with exit code $exitCode"
}

$targetDir = if ($env:CARGO_TARGET_DIR) { $env:CARGO_TARGET_DIR } else { Join-Path $root 'target' }
$builtExe = Join-Path $targetDir 'release\voocat.exe'
if (-not (Test-Path $builtExe)) {
  throw "Built executable not found: $builtExe"
}

$distDir = Join-Path $root 'dist'
New-Item -ItemType Directory -Force $distDir | Out-Null
$distExe = Join-Path $distDir 'voocat.exe'
Copy-Item -Force $builtExe $distExe

$name = "voocat-$ver-windows-x86_64"
$stage = Join-Path $env:TEMP ("voocat-pkg-" + [guid]::NewGuid().ToString('N'))
$stageApp = Join-Path $stage $name
New-Item -ItemType Directory -Force $stageApp | Out-Null

try {
  Copy-Item -Force $distExe (Join-Path $stageApp 'voocat.exe')
  Copy-Item -Force (Join-Path $root 'README.md') (Join-Path $stageApp 'README.md')

  $zipPath = Join-Path $distDir "$name.zip"
  $shaPath = Join-Path $distDir "$name.sha256"
  if (Test-Path $zipPath) { Remove-Item -Force $zipPath }
  if (Test-Path $shaPath) { Remove-Item -Force $shaPath }

  Compress-Archive -Path $stageApp -DestinationPath $zipPath -CompressionLevel Optimal
  $hash = (Get-FileHash -Path $zipPath -Algorithm SHA256).Hash.ToLowerInvariant()
  "$hash  $name.zip" | Set-Content -Path $shaPath -Encoding ASCII

  $bytes = (Get-Item $zipPath).Length
  Write-Host "Packaged dist\$name.zip ($bytes bytes)"
  Write-Host "SHA256: $hash"
  Write-Host "Unzip and double-click voocat.exe to launch."
} finally {
  if (Test-Path $stage) {
    Remove-Item -Force -Recurse $stage
  }
}

Start-Process explorer.exe $distDir
