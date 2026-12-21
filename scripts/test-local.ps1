# Test local daemon dynamic port and APIs
$DataDir = Join-Path $PSScriptRoot "..\data_test"
if (Test-Path $DataDir) { Remove-Item -Recurse -Force $DataDir }
New-Item -ItemType Directory -Force -Path $DataDir | Out-Null

$Exe = Join-Path $PSScriptRoot "..\target\debug\lan-mesh-daemon.exe"
Write-Host "Starting daemon process..." -ForegroundColor Cyan

$proc = Start-Process -FilePath $Exe -ArgumentList "--host 127.0.0.1 --port 0 --data-dir `"$DataDir`"" -PassThru
Start-Sleep -Milliseconds 1500

try {
    $portFile = Join-Path $DataDir "daemon.port"
    if (-not (Test-Path $portFile)) {
        throw "daemon.port file was not created!"
    }

    $port = (Get-Content $portFile).Trim()
    Write-Host "Daemon started successfully on dynamic port: $port" -ForegroundColor Green

    # Test /api/v1/status
    $statusUrl = "http://127.0.0.1:$port/api/v1/status"
    $status = Invoke-RestMethod -Uri $statusUrl
    Write-Host "-> /api/v1/status Success: $($status.success)" -ForegroundColor Green
    Write-Host "   Node Name: $($status.data.node.name)"
    Write-Host "   Physical MAC: $($status.data.node.mac_address)"
    Write-Host "   Listening Port: $($status.data.node.port)"

    # Test /api/v1/node
    $nodeUrl = "http://127.0.0.1:$port/api/v1/node"
    $node = Invoke-RestMethod -Uri $nodeUrl
    Write-Host "-> /api/v1/node Success: $($node.success), MAC: $($node.data.mac_address)" -ForegroundColor Green

    # Test /api/v1/peers
    $peersUrl = "http://127.0.0.1:$port/api/v1/peers"
    $peers = Invoke-RestMethod -Uri $peersUrl
    Write-Host "-> /api/v1/peers Success: $($peers.success)" -ForegroundColor Green

    # Test /api/v1/clipboard
    $clipUrl = "http://127.0.0.1:$port/api/v1/clipboard"
    $clipBody = @{ content_type = "text/plain"; data = "Hello LanMesh Local Loopback Test" } | ConvertTo-Json
    $clip = Invoke-RestMethod -Uri $clipUrl -Method Post -Body $clipBody -ContentType "application/json"
    Write-Host "-> /api/v1/clipboard POST Success: $($clip.success)" -ForegroundColor Green

    # Test /api/v1/ws (WebSocket upgrade)
    $ws = New-Object System.Net.WebSockets.ClientWebSocket
    $cts = New-Object System.Threading.CancellationTokenSource(4000)
    $wsUri = [System.Uri]"ws://127.0.0.1:$port/api/v1/ws"
    $connectTask = $ws.ConnectAsync($wsUri, $cts.Token)
    $connectTask.Wait()
    Write-Host "-> /api/v1/ws WebSocket State: $($ws.State)" -ForegroundColor Green
    $ws.Dispose()

    Write-Host "`nAll Phase 1 local tests passed successfully!" -ForegroundColor Green
} finally {
    Stop-Process -Id $proc.Id -Force -ErrorAction SilentlyContinue
    if (Test-Path $DataDir) { Remove-Item -Recurse -Force $DataDir }
}
