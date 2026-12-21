param(
    [string]$PortFile = ""
)

if (-not $PortFile) {
    $PortFile = Join-Path $PSScriptRoot "..\data\daemon.port"
}

# Wait up to 45 seconds for the daemon to start and write daemon.port
$count = 0
while (-not (Test-Path $PortFile) -and $count -lt 90) {
    Start-Sleep -Milliseconds 500
    $count++
}

if (Test-Path $PortFile) {
    try {
        $port = (Get-Content $PortFile -Raw).Trim()
        if ($port) {
            # Probe HTTP health endpoint to ensure server is actually responding before opening browser
            $ready = $false
            for ($i = 0; $i -lt 30; $i++) {
                try {
                    $res = Invoke-WebRequest -Uri "http://127.0.0.1:$port/api/v1/node" -UseBasicParsing -TimeoutSec 1 -ErrorAction Stop
                    if ($res.StatusCode -eq 200) {
                        $ready = $true
                        break
                    }
                } catch {
                    Start-Sleep -Milliseconds 500
                }
            }

            if ($ready) {
                Write-Host ">> LanMesh Core bound and listening on port $port. Opening Web Console..." -ForegroundColor Green
                Start-Process "http://127.0.0.1:$port"
            } else {
                # Fallback to direct open if probe timed out
                Start-Process "http://127.0.0.1:$port"
            }
        }
    } catch {}
}
