<#
.SYNOPSIS
    Deontology Clearing — Phase 3 API & Cryptographic Smoke Verification (PowerShell 5.1+ / 7+)
.EXAMPLE
    .\scripts\verify_phase3.ps1
    .\scripts\verify_phase3.ps1 -BaseUrl "http://localhost:8080" -AdminApiKey "your_key"
#>
param(
    [string]$BaseUrl = "http://localhost:8080",
    [string]$AdminApiKey = ""
)

$ErrorActionPreference = "Stop"
$BaseUrl = $BaseUrl.TrimEnd('/')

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

$AdminHeaders = @{ "X-Admin-API-Key" = $AdminApiKey }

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

Write-Host "=== Deontology Clearing Phase 3 Verification ===" -ForegroundColor Cyan

# 1. Health check
$health = Invoke-RestMethod -Method Get -Uri "$BaseUrl/health"
if ($health.status -ne "ok" -or $health.db -ne "connected") {
    throw "FAIL 1/10: /health returned unexpected payload: $($health | ConvertTo-Json -Compress)"
}
Write-Host "PASS 1/10: GET /health -> ok (db=connected, demo_mode=$($health.demo_mode))" -ForegroundColor Green

# 2. Embedded JSON Schema endpoint
$schema = Invoke-RestMethod -Method Get -Uri "$BaseUrl/v1/schema"
if ($schema.'$id' -ne "https://schema.deontology.clearing/v1/attestation.schema.json") {
    throw "FAIL 2/10: Unexpected schema `$id: $($schema.'$id')"
}
Write-Host "PASS 2/10: GET /v1/schema -> Draft 2020-12 schema served" -ForegroundColor Green

# 3. Admin auth enforcement on POST /v1/demo/seed
$unauthCode = Get-HttpStatusCode {
    Invoke-RestMethod -Method Post -Uri "$BaseUrl/v1/demo/seed"
}
if ($unauthCode -ne 401) {
    throw "FAIL 3/10: Expected 401 without X-Admin-API-Key, got $unauthCode"
}
Write-Host "PASS 3/10: POST /v1/demo/seed rejected without admin key (401)" -ForegroundColor Green

# 4. Seed demo dataset (idempotent)
$seed = Invoke-RestMethod -Method Post -Uri "$BaseUrl/v1/demo/seed" -Headers $AdminHeaders
Write-Host "PASS 4/10: POST /v1/demo/seed ok (already_seeded=$($seed.already_seeded), attestations=$($seed.attestations_seeded))" -ForegroundColor Green

# 5. Public Deontology Status API (strict data minimization)
$lei = "5493008H4K3J9L2M1N34" # Meridian Supply (UNPAID_FINAL_AWARD superseded by SETTLED)
$statusRaw = Invoke-RestMethod -Method Get -Uri "$BaseUrl/v1/status/$lei"
$statusJson = $statusRaw | ConvertTo-Json -Depth 5
foreach ($forbidden in @("case_reference", "award_sha256", "optin_clause_sha256", "tax_id_salted_sha256", "canonical_payload_text")) {
    if ($statusJson -match $forbidden) {
        throw "FAIL 5/10: Sensitive field '$forbidden' leaked on /v1/status/$lei"
    }
}
if ($statusRaw.status -ne "SETTLED") {
    throw "FAIL 5/10: Expected SETTLED for Meridian Supply, got $($statusRaw.status)"
}
Write-Host "PASS 5/10: GET /v1/status/$lei -> SETTLED (data-minimized)" -ForegroundColor Green

# 6. README alias route /v1/entities/:lei/status
$aliasStatus = Invoke-RestMethod -Method Get -Uri "$BaseUrl/v1/entities/$lei/status"
if ($aliasStatus.entry_id -ne $statusRaw.entry_id) {
    throw "FAIL 6/10: Alias route /v1/entities/:lei/status mismatch"
}
Write-Host "PASS 6/10: GET /v1/entities/$lei/status -> alias matches" -ForegroundColor Green

# 7. Full cryptographic ledger audit
$verify = Invoke-RestMethod -Method Get -Uri "$BaseUrl/v1/ledger/verify"
if (-not $verify.valid -or $verify.failures.Count -ne 0 -or $verify.entries_checked -lt 4) {
    throw "FAIL 7/10: Ledger audit failed: $($verify | ConvertTo-Json -Depth 6)"
}
Write-Host "PASS 7/10: GET /v1/ledger/verify -> valid=true ($($verify.entries_checked) entries, $($verify.merkle_roots_checked) Merkle roots)" -ForegroundColor Green

# 8. RFC 6962 inclusion proof verification
$proof = Invoke-RestMethod -Method Get -Uri "$BaseUrl/v1/proofs/$($statusRaw.entry_id)"
if (-not $proof.verified_server_side -or $proof.anchored_merkle_root -ne $proof.proof.root_hex) {
    throw "FAIL 8/10: Merkle inclusion proof verification failed"
}
Write-Host "PASS 8/10: GET /v1/proofs/$($statusRaw.entry_id) -> verified_server_side=true (tree_size=$($proof.proof.tree_size))" -ForegroundColor Green

# 9. Anti-collusion 35% cap monitoring & 3-layer revenue telemetry
$shares = Invoke-RestMethod -Method Get -Uri "$BaseUrl/v1/governance/chamber-share"
$sg = $shares | Where-Object { $_.chamber_id -eq "CHAMBER-SG-001" }
if (-not $sg) {
    throw "FAIL 9/10: CHAMBER-SG-001 missing in /v1/governance/chamber-share"
}
$rev = Invoke-RestMethod -Method Get -Uri "$BaseUrl/v1/metrics/revenue" -Headers $AdminHeaders
Write-Host "PASS 9/10: Governance & revenue views ok (SG share=$($sg.share_pct)%, exceeds_35pct=$($sg.exceeds_35pct_cap), total_rev=$($rev.total_accrued_revenue_usd) USD)" -ForegroundColor Green

# 10. Negative guardrail tests (NATURAL PERSON rejected; malformed attestation rejected)
$natPersonBody = @{
    entity_type = "INDIVIDUAL"
    lei = "5493009A1B2C3D4E5F67"
    legal_name = "John Doe"
    jurisdiction_iso2 = "US"
    tax_id = "123-45-6789"
} | ConvertTo-Json
$natCode = Get-HttpStatusCode {
    Invoke-RestMethod -Method Post -Uri "$BaseUrl/v1/entities" -Headers $AdminHeaders -ContentType "application/json" -Body $natPersonBody
}
$badAttCode = Get-HttpStatusCode {
    Invoke-RestMethod -Method Post -Uri "$BaseUrl/v1/attestations" -ContentType "application/json" -Body '{"extra_field":true}'
}
if ($natCode -ne 422 -or $badAttCode -ne 422) {
    throw "FAIL 10/10: Expected 422 for non-LEGAL_ENTITY ($natCode) and invalid attestation ($badAttCode)"
}
Write-Host "PASS 10/10: Guardrails blocked non-LEGAL_ENTITY (422) and invalid attestation (422)" -ForegroundColor Green

Write-Host "`nAll 10 Phase 3 checks passed." -ForegroundColor Cyan
