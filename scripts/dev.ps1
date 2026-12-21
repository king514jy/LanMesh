# Start LanMesh Daemon locally for development
param (
    [int]$Port = 0,
    [string]$HostIp = "127.0.0.1",
    [string]$ShareDir = ""
)

Write-Host "========================================" -ForegroundColor Cyan
Write-Host " Starting LanMesh Daemon in Dev Mode    " -ForegroundColor Cyan
Write-Host "========================================" -ForegroundColor Cyan

$Cmd = "cargo run --bin lan-mesh-daemon -- --host $HostIp --port $Port"
if ($ShareDir -ne "") {
    $Cmd += " --share `"$ShareDir`""
}

Write-Host "Executing: $Cmd" -ForegroundColor Yellow
Invoke-Expression $Cmd
