<#
.SYNOPSIS
    Deontology Clearing — Phase 4 Web Portal & Proxy Verification (PowerShell 5.1+ / 7+)
.EXAMPLE
    .\scripts\verify_phase4.ps1
    .\scripts\verify_phase4.ps1 -WebUrl "http://localhost:3000" -AdminApiKey "your_key"
#>
param(
    [string]$WebUrl = "http://localhost:3000",
    [string]$AdminApiKey = ""
)

$ErrorActionPreference = "Stop"
$WebUrl = $WebUrl.TrimEnd('/')

if ([string]::IsNullOrWhiteSpace($AdminApiKey) -and (Test-Path ".env")) {
    Get-Content ".env" | ForEach-Object {
        if ($_ -match '^\s*ADMIN_API_KEY\s*=\s*(.+)\s*$') {
            $AdminApiKey = $Matches[1].Trim().Trim('"').Trim("'")
        }
    }
}
if ([string]::IsNullOrWhiteSpace($AdminApiKey)) {
    $AdminApiKey = "replace_with_openssl_rand_hex_32"
}

function Get-HttpStatusCode {
    param([scriptblock]$Action)
    try {
        $null = & $Action
        return 200
    } catch {
        if ($_.Exception.Response -and $_.Exception.Response.StatusCode) {
            return [int]$_.Exception.Response.StatusCode
        }
        throw
    }
}

Write-Host "=== Deontology Clearing Phase 4 Verification ===" -ForegroundColor Cyan

# 1. Next.js runtime health
$webHealth = Invoke-RestMethod -Method Get -Uri "$WebUrl/api/health"
if ($webHealth.status -ne "ok" -or $webHealth.service -ne "deontology-web") {
    throw "FAIL 1/7: Unexpected /api/health payload: $($webHealth | ConvertTo-Json -Compress)"
}
Write-Host "PASS 1/7: GET /api/health -> ok (service=deontology-web)" -ForegroundColor Green

# 2. SSR route availability
foreach ($route in @("/", "/verify", "/governance", "/console")) {
    $resp = Invoke-WebRequest -UseBasicParsing -Method Get -Uri "$WebUrl$route"
    if ($resp.StatusCode -ne 200) {
        throw "FAIL 2/7: Route $route returned HTTP $($resp.StatusCode)"
    }
}
Write-Host "PASS 2/7: SSR routes /, /verify, /governance, /console -> HTTP 200" -ForegroundColor Green

# 3. Same-origin proxy -> deontology-api /health
$apiHealth = Invoke-RestMethod -Method Get -Uri "$WebUrl/api/backend/health"
if ($apiHealth.status -ne "ok" -or $apiHealth.db -ne "connected") {
    throw "FAIL 3/7: Proxy /api/backend/health failed: $($apiHealth | ConvertTo-Json -Compress)"
}
Write-Host "PASS 3/7: GET /api/backend/health -> ok (db=connected, demo_mode=$($apiHealth.demo_mode))" -ForegroundColor Green

# 4. Proxy -> public ledger audit
$verify = Invoke-RestMethod -Method Get -Uri "$WebUrl/api/backend/v1/ledger/verify"
if (-not $verify.valid) {
    throw "FAIL 4/7: Proxy ledger audit returned valid=false"
}
Write-Host "PASS 4/7: GET /api/backend/v1/ledger/verify -> valid=true ($($verify.entries_checked) entries)" -ForegroundColor Green

# 5. Proxy -> governance 35% cap view
$shares = Invoke-RestMethod -Method Get -Uri "$WebUrl/api/backend/v1/governance/chamber-share"
Write-Host "PASS 5/7: GET /api/backend/v1/governance/chamber-share -> $($shares.Count) chambers" -ForegroundColor Green

# 6. Proxy auth passthrough on admin endpoint
$unauthCode = Get-HttpStatusCode {
    Invoke-RestMethod -Method Get -Uri "$WebUrl/api/backend/v1/metrics/revenue"
}
if ($unauthCode -ne 401) {
    throw "FAIL 6/7: Expected 401 without X-Admin-API-Key, got $unauthCode"
}
$rev = Invoke-RestMethod -Method Get -Uri "$WebUrl/api/backend/v1/metrics/revenue" -Headers @{ "X-Admin-API-Key" = $AdminApiKey }
Write-Host "PASS 6/7: Admin proxy auth verified (401 unauth, 200 auth; total_rev=$($rev.total_accrued_revenue_usd) USD)" -ForegroundColor Green

# 7. Proxy allowlist guardrail blocks non-API paths
$blockedCode = Get-HttpStatusCode {
    Invoke-RestMethod -Method Get -Uri "$WebUrl/api/backend/etc/passwd"
}
if ($blockedCode -ne 403) {
    throw "FAIL 7/7: Expected 403 for disallowed proxy path, got $blockedCode"
}
Write-Host "PASS 7/7: Proxy allowlist blocked disallowed path (403)" -ForegroundColor Green

Write-Host "`nAll 7 Phase 4 checks passed." -ForegroundColor Cyan
