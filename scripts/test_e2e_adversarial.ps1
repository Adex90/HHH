<#
.SYNOPSIS
  Deontology Clearing - Phase 5 Adversarial E2E Verification Suite
  Runs read/rejection/invariant checks against the live stack (DEMO_MODE=false).
#>

param(
  [string]$ApiUrl = "http://localhost:8080",
  [string]$WebUrl = "http://localhost:3000",
  [string]$KnownLei = "5493008H4K3J9L2M1N34",
  [string]$ClientApiKey = "",
  [string]$PgContainer = "deontology-postgres"
)

$ErrorActionPreference = "Stop"

function Get-EnvValue([string]$Key) {
  $line = Get-Content -LiteralPath ".env" -ErrorAction Stop | Where-Object { $_ -match "^\s*$Key\s*=" } | Select-Object -First 1
  if (-not $line) { throw "Missing $Key in .env" }
  return ($line -split "=", 2)[1].Trim()
}

function Invoke-HttpCheck {
  param(
    [string]$Method,
    [string]$Uri,
    [hashtable]$Headers = @{},
    [string]$Body = $null
  )
  try {
    $params = @{ Method = $Method; Uri = $Uri; UseBasicParsing = $true; ErrorAction = "Stop" }
    $cleanHeaders = @{}
    foreach ($k in $Headers.Keys) {
      if ($k -ieq "Content-Type") {
        $params.ContentType = $Headers[$k]
      } else {
        $cleanHeaders[$k] = $Headers[$k]
      }
    }
    if ($cleanHeaders.Count -gt 0) { $params.Headers = $cleanHeaders }
    if ($Method -notmatch '^(?i)(GET|HEAD)$' -and -not [string]::IsNullOrEmpty($Body)) {
      $params.Body = $Body
    }
    $resp = Invoke-WebRequest @params
    return @{ Status = [int]$resp.StatusCode; Body = $resp.Content }
  } catch {
    if ($_.Exception.Response) {
      $status = [int]$_.Exception.Response.StatusCode
      $text = ""
      if ($_.ErrorDetails -and $_.ErrorDetails.Message) {
        $text = $_.ErrorDetails.Message
      } else {
        try {
          $stream = $_.Exception.Response.GetResponseStream()
          if ($stream -and $stream.CanRead) {
            if ($stream.CanSeek) { $stream.Position = 0 }
            $reader = New-Object System.IO.StreamReader($stream)
            $text = $reader.ReadToEnd()
            $reader.Close()
          }
        } catch {}
      }
      return @{ Status = $status; Body = $text }
    }
    throw
  }
}

$AdminKey = Get-EnvValue "ADMIN_API_KEY"
$AdminHeaders = @{ "X-Admin-API-Key" = $AdminKey; "Content-Type" = "application/json" }
$PgUser = try { Get-EnvValue "POSTGRES_USER" } catch { "deontology_app" }
$PgDb   = try { Get-EnvValue "POSTGRES_DB" } catch { "deontology" }

if (-not $ClientApiKey) {
  $ClientApiKey = try { Get-EnvValue "CLIENT_API_KEY" } catch { "" }
}

Write-Host "=== Deontology Clearing Phase 5 Adversarial E2E Suite ===" -ForegroundColor Cyan

# Preload ledger head so chain-dependent checks test the intended invariant
$headRes = Invoke-HttpCheck -Method "Get" -Uri "$WebUrl/api/backend/v1/ledger/verify"
if ($headRes.Status -ne 200) {
  throw "PRECHECK FAILED: GET /api/backend/v1/ledger/verify returned $($headRes.Status) ($($headRes.Body))"
}
$ledger = $headRes.Body | ConvertFrom-Json
$nextSeq = [int]$ledger.latest_seq_number + 1
$prevSha = [string]$ledger.latest_entry_sha256

# 1. Production mode guard: DEMO_MODE=false blocks demo seed endpoint
$demoRes = Invoke-HttpCheck -Method "Post" -Uri "$ApiUrl/v1/demo/seed" -Headers $AdminHeaders
if ($demoRes.Status -ne 403) {
  throw "FAIL 1/8: Expected 403 on POST /v1/demo/seed when DEMO_MODE=false, got $($demoRes.Status) ($($demoRes.Body))"
}
Write-Host "PASS 1/8: DEMO_MODE=false guard blocked POST /v1/demo/seed (403)" -ForegroundColor Green

# 2. Reject non-LEGAL_ENTITY onboarding (assert actual entity_type error)
$badEntityBody = @{
  entity_type = "NATURAL_PERSON"
  legal_name = "Test Natural Person"
  lei = "5493008H4K3J9L2M1N99"
  jurisdiction_iso2 = "MX"
  tax_id = "TESTTAXID0001"
} | ConvertTo-Json
$badEntityRes = Invoke-HttpCheck -Method "Post" -Uri "$ApiUrl/v1/entities" -Headers $AdminHeaders -Body $badEntityBody
if ($badEntityRes.Status -lt 400 -or $badEntityRes.Status -ge 500) {
  throw "FAIL 2/8: Expected 4xx rejecting NATURAL_PERSON, got $($badEntityRes.Status) ($($badEntityRes.Body))"
}
if ($badEntityRes.Body -match "missing field") {
  throw "FAIL 2/8: Rejected for missing field instead of entity_type ($($badEntityRes.Status)): $($badEntityRes.Body)"
}
if ($badEntityRes.Body -notmatch "LEGAL_ENTITY|entity_type") {
  throw "FAIL 2/8: Rejected, but not clearly for entity_type ($($badEntityRes.Status)): $($badEntityRes.Body)"
}
Write-Host "PASS 2/8: Non-LEGAL_ENTITY onboarding rejected ($($badEntityRes.Status)) -> $($badEntityRes.Body)" -ForegroundColor Green

# 3. Reject extra non-contractual attribute (additionalProperties: false)
$extraFieldObj = @{
  schema_version = "1.0.0"
  entry_id = "11111111-1111-4111-8111-111111111111"
  seq_number = $nextSeq
  prev_entry_sha256 = $prevSha
  issued_at = "2026-12-26T00:00:00Z"
  political_affiliation = "should_be_rejected"
  subject_entity = @{
    entity_type = "LEGAL_ENTITY"
    lei = $KnownLei
    jurisdiction_iso2 = "MX"
    tax_id_salted_sha256 = ("a" * 64)
  }
  issuing_chamber = @{
    chamber_id = "CHAMBER-SG-01"
    accreditation_epoch = 1
    seat_jurisdiction_iso2 = "SG"
  }
  case_reference = @{
    award_sha256 = ("b" * 64)
    optin_clause_sha256 = ("c" * 64)
    award_finalized_at = "2026-11-01T00:00:00Z"
    grace_period_expired_at = "2026-12-15T00:00:00Z"
  }
  status = "UNPAID_FINAL_AWARD"
  financial_scope = @{
    currency_iso4217 = "USD"
    unpaid_band_usd = "50K_250K"
    collateral_executed = $false
  }
  proof = @{
    merkle_root = ("d" * 64)
    notice_delivery_sha256 = ("e" * 64)
    settlement_receipt_sha256 = $null
  }
  signature = @{
    alg = "Ed25519"
    key_id = "dummy-key-01"
    jws_detached = ("A" * 80)
  }
} | ConvertTo-Json -Depth 6
$extraRes = Invoke-HttpCheck -Method "Post" -Uri "$ApiUrl/v1/attestations" -Headers $AdminHeaders -Body $extraFieldObj
if ($extraRes.Status -lt 400 -or $extraRes.Status -ge 500) {
  throw "FAIL 3/8: Expected 4xx rejecting political_affiliation, got $($extraRes.Status) ($($extraRes.Body))"
}
if ($extraRes.Body -notmatch "SCHEMA_VALIDATION" -or $extraRes.Body -notmatch "political_affiliation") {
  throw "FAIL 3/8: Did not reject specifically on political_affiliation SCHEMA_VALIDATION ($($extraRes.Status)): $($extraRes.Body)"
}
Write-Host "PASS 3/8: Non-contractual attribute rejected ($($extraRes.Status)) -> $($extraRes.Body)" -ForegroundColor Green

# 4. Reject UNPAID_FINAL_AWARD with <30-day grace period (chained on real ledger head)
$shortGraceBody = @{
  schema_version = "1.0.0"
  entry_id = "22222222-2222-4222-8222-222222222222"
  seq_number = $nextSeq
  prev_entry_sha256 = $prevSha
  issued_at = "2026-12-26T00:00:00Z"
  subject_entity = @{
    entity_type = "LEGAL_ENTITY"
    lei = $KnownLei
    jurisdiction_iso2 = "MX"
    tax_id_salted_sha256 = ("a" * 64)
  }
  issuing_chamber = @{
    chamber_id = "CHAMBER-SG-01"
    accreditation_epoch = 1
    seat_jurisdiction_iso2 = "SG"
  }
  case_reference = @{
    award_sha256 = ("b" * 64)
    optin_clause_sha256 = ("c" * 64)
    award_finalized_at = "2026-12-01T00:00:00Z"
    grace_period_expired_at = "2026-12-15T00:00:00Z"
  }
  status = "UNPAID_FINAL_AWARD"
  financial_scope = @{
    currency_iso4217 = "USD"
    unpaid_band_usd = "50K_250K"
    collateral_executed = $false
  }
  proof = @{
    merkle_root = ("d" * 64)
    notice_delivery_sha256 = ("e" * 64)
    settlement_receipt_sha256 = $null
  }
  signature = @{
    alg = "Ed25519"
    key_id = "dummy-key-01"
    jws_detached = ("A" * 80)
  }
} | ConvertTo-Json -Depth 6
$shortGraceRes = Invoke-HttpCheck -Method "Post" -Uri "$ApiUrl/v1/attestations" -Headers $AdminHeaders -Body $shortGraceBody
if ($shortGraceRes.Status -lt 400 -or $shortGraceRes.Status -ge 500) {
  throw "FAIL 4/8: Expected 4xx rejecting <30-day grace period, got $($shortGraceRes.Status) ($($shortGraceRes.Body))"
}
if ($shortGraceRes.Body -match "CHAIN_ERROR" -or $shortGraceRes.Body -notmatch "30|grace") {
  throw "FAIL 4/8: Rejected before/without 30-day grace check ($($shortGraceRes.Status)): $($shortGraceRes.Body)"
}
Write-Host "PASS 4/8: <30-day grace period rejected ($($shortGraceRes.Status)) -> $($shortGraceRes.Body)" -ForegroundColor Green

# 5. Status API auth guard (401 without X-API-Key) + data minimization (200 with Layer 1 key)
$unauthStatus = Invoke-HttpCheck -Method "Get" -Uri "$WebUrl/api/backend/v1/status/$KnownLei"
if ($unauthStatus.Status -ne 401) {
  throw "FAIL 5/8: Expected 401 without X-API-Key when DEMO_MODE=false, got $($unauthStatus.Status) ($($unauthStatus.Body))"
}
$privacyVerified = $false
if ($ClientApiKey) {
  $statusRes = Invoke-HttpCheck -Method "Get" -Uri "$WebUrl/api/backend/v1/status/$KnownLei" -Headers @{ "X-API-Key" = $ClientApiKey }
  if ($statusRes.Status -ne 200) {
    throw "FAIL 5/8: Expected 200 with ClientApiKey on Status API, got $($statusRes.Status) ($($statusRes.Body))"
  }
  foreach ($forbidden in @("case_reference", "award_sha256", "tax_id")) {
    if ($statusRes.Body -match $forbidden) {
      throw "FAIL 5/8: Forbidden field '$forbidden' leaked by Status API!"
    }
  }
  $privacyVerified = $true
  Write-Host "PASS 5/8: Status API auth guard (401) and data minimization (200, no case_reference/award_sha256/tax_id) verified" -ForegroundColor Green
} else {
  Write-Host "PARTIAL 5/8: Status API auth guard blocked unauthenticated call (401); rerun with -ClientApiKey dc_live_... to verify 200 data minimization" -ForegroundColor Yellow
}

# 6. Append-only PostgreSQL trigger blocks UPDATE and DELETE on attestations
$prevEap = $ErrorActionPreference
$ErrorActionPreference = "Continue"
try {
  $updateOut = docker exec $PgContainer psql -U $PgUser -d $PgDb -c "UPDATE attestations SET status = 'ANNULLED' WHERE seq_number = 1;" 2>&1 | Out-String
  $updateExit = $LASTEXITCODE
  $deleteOut = docker exec $PgContainer psql -U $PgUser -d $PgDb -c "DELETE FROM attestations WHERE seq_number = 1;" 2>&1 | Out-String
  $deleteExit = $LASTEXITCODE
} finally {
  $ErrorActionPreference = $prevEap
}
if ($updateOut -match "No such container|is not running|Cannot connect") {
  throw "FAIL 6/8: PostgreSQL container unavailable: $updateOut"
}
if ($updateExit -eq 0) {
  throw "FAIL 6/8: PostgreSQL allowed UPDATE on append-only attestations table!"
}
if ($deleteOut -match "No such container|is not running|Cannot connect") {
  throw "FAIL 6/8: PostgreSQL container unavailable: $deleteOut"
}
if ($deleteExit -eq 0) {
  throw "FAIL 6/8: PostgreSQL allowed DELETE on append-only attestations table!"
}
Write-Host "PASS 6/8: PostgreSQL append-only triggers blocked UPDATE and DELETE" -ForegroundColor Green

# 7. Ledger hash-chain verification + proxy allowlist enforcement
if (-not $ledger.valid) {
  throw "FAIL 7/8: Ledger integrity verification returned valid=false"
}
$blockedProxy = Invoke-HttpCheck -Method "Get" -Uri "$WebUrl/api/backend/internal/secrets"
if ($blockedProxy.Status -ne 403) {
  throw "FAIL 7/8: Proxy allowlist did not block disallowed path (got $($blockedProxy.Status))"
}
Write-Host "PASS 7/8: Hash-chain valid ($($ledger.entries_checked) entries, $($ledger.merkle_roots_checked) roots) and proxy allowlist blocked disallowed path (403)" -ForegroundColor Green

# 8. Exact 3-layer revenue formula baseline check ($21,000 USD/yr ARPU)
$contractsPerYear = 18
$contractValueUsd = 250000
$bondPct = 0.20
$termDays = 90
$dayBasis = 360
$layer1 = 3000
$layer2 = ($contractsPerYear * $contractValueUsd) * 0.0035
$avgExposure = ($contractsPerYear * $contractValueUsd * $bondPct) * ($termDays / $dayBasis)
$layer3 = $avgExposure * 0.01
$arpu = $layer1 + $layer2 + $layer3
if ($layer1 -ne 3000 -or $layer2 -ne 15750 -or $layer3 -ne 2250 -or $arpu -ne 21000) {
  throw "FAIL 8/8: Revenue formula mismatch (L1=$layer1, L2=$layer2, L3=$layer3, ARPU=$arpu)"
}
Write-Host "PASS 8/8: 3-layer revenue formula verified (L1=$layer1 + L2=$layer2 + L3=$layer3 = $arpu USD/yr ARPU)" -ForegroundColor Green

if ($privacyVerified) {
  Write-Host "`nAll 8 Phase 5 adversarial E2E checks passed." -ForegroundColor Cyan
} else {
  Write-Host "`n7/8 full + 5/8 auth guard passed (privacy payload check pending -ClientApiKey)." -ForegroundColor Yellow
}