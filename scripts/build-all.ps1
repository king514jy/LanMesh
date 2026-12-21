# Build all LanMesh release binaries and client packages
Write-Host "========================================" -ForegroundColor Cyan
Write-Host " Building LanMesh Release Packages      " -ForegroundColor Cyan
Write-Host "========================================" -ForegroundColor Cyan

# 1. Build Rust Daemon
Write-Host "`n[1/2] Building Rust lan-mesh-daemon (release)..." -ForegroundColor Yellow
cargo build --release --bin lan-mesh-daemon
if ($LASTEXITCODE -ne 0) {
    Write-Host "Failed to build lan-mesh-daemon!" -ForegroundColor Red
    exit 1
}
Write-Host "Rust Daemon build succeeded: target/release/lan-mesh-daemon.exe" -ForegroundColor Green

# 2. Build Flutter Client
Write-Host "`n[2/2] Building Flutter Client (Windows Desktop)..." -ForegroundColor Yellow
Push-Location apps/flutter-client
flutter build windows --release
$FlutterExit = $LASTEXITCODE
Pop-Location

if ($FlutterExit -ne 0) {
    Write-Host "Failed to build Flutter client!" -ForegroundColor Red
    exit 1
}
Write-Host "Flutter Client build succeeded!" -ForegroundColor Green
Write-Host "`nAll packages built successfully!" -ForegroundColor Cyan
