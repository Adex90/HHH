<#
.SYNOPSIS
  Deontology Clearing - 90-Day Chamber Key Revocation & Governance Quarantine E2E Test.
  Default mode validates signed payloads & 90-day cutoff without mutating the append-only DB.
  Pass -AllowMutateLedger ONLY against a disposable stack/database to execute full E2E writes.
#>

param(
  [string]$ApiUrl = "http://localhost:8080",
  [string]$ClientApiKey = "",
  [switch]$AllowMutateLedger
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
      if ($k -ieq "Content-Type") { $params.ContentType = $Headers[$k] }
      else { $cleanHeaders[$k] = $Headers[$k] }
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
      }
      return @{ Status = $status; Body = $text }
    }
    throw
  }
}

$AdminKey = Get-EnvValue "ADMIN_API_KEY"
$Headers = @{ "X-Admin-API-Key" = $AdminKey }

Write-Host "=== Deontology Clearing 90-Day Quarantine E2E Test ===" -ForegroundColor Cyan

$ledger = Invoke-RestMethod -Method Get -Uri "$ApiUrl/v1/ledger/verify"
$prevSeq = if ($null -ne $ledger.latest_seq_number) { [int]$ledger.latest_seq_number } else { 0 }
$prevSha = if ($ledger.latest_entry_sha256) { [string]$ledger.latest_entry_sha256 } else { ("0" * 64) }

$entities = @(Invoke-RestMethod -Method Get -Uri "$ApiUrl/v1/entities" -Headers $Headers)
if ($entities.Count -eq 0) { throw "No entities found; onboard a LEGAL_ENTITY or run seed.ps1 first." }
$entity = $entities[0]

$contracts = @(Invoke-RestMethod -Method Get -Uri "$ApiUrl/v1/contracts" -Headers $Headers)
$optinHash = ""
if ($contracts.Count -gt 0 -and $null -ne $contracts[0] -and -not [string]::IsNullOrWhiteSpace([string]$contracts[0].optin_clause_sha256)) {
  $optinHash = [string]$contracts[0].optin_clause_sha256
} else {
  $sha = [System.Security.Cryptography.SHA256]::Create()
  try {
    $bytes = $sha.ComputeHash([System.Text.Encoding]::UTF8.GetBytes("quarantine-test-optin"))
    $optinHash = ($bytes | ForEach-Object { $_.ToString("x2") }) -join ""
  } finally {
    $sha.Dispose()
  }
}

cargo build --quiet --bin dc_sign
if ($LASTEXITCODE -ne 0) { throw "Failed to build dc_sign" }

$suffix = (Get-Date -Format "yyyyMMddHHmmss")
if ([string]::IsNullOrWhiteSpace($prevSha)) { $prevSha = ("0" * 64) }
foreach ($p in @(
  @{ Name = "prev-hash";       Value = $prevSha },
  @{ Name = "entity-lei";      Value = $entity.lei },
  @{ Name = "entity-iso2";     Value = $entity.jurisdiction_iso2 },
  @{ Name = "entity-tax-hash"; Value = $entity.tax_id_salted_sha256 },
  @{ Name = "optin-hash";      Value = $optinHash },
  @{ Name = "suffix";          Value = $suffix }
)) {
  if ([string]::IsNullOrWhiteSpace([string]$p.Value)) {
    throw "Parametro vacio para dc_sign: --$($p.Name) (contracts=$($contracts.Count))"
  }
}
$bundleJson = & ".\target\debug\dc_sign.exe" quarantine `
  --prev-seq $prevSeq `
  --prev-hash $prevSha `
  --entity-lei $entity.lei `
  --entity-iso2 $entity.jurisdiction_iso2 `
  --entity-tax-hash $entity.tax_id_salted_sha256 `
  --optin-hash $optinHash `
  --suffix $suffix
if ($LASTEXITCODE -ne 0) { throw "dc_sign quarantine failed" }
$b = $bundleJson | ConvertFrom-Json

# Local verification of 90-day policy cutoff
$cutoff = [DateTimeOffset]::Parse($b.cutoff_90d_iso)
$staleTs = [DateTimeOffset]::Parse($b.stale_att.issued_at)
$recentTs = [DateTimeOffset]::Parse($b.recent_att.issued_at)
if (-not ($staleTs -lt $cutoff -and $recentTs -ge $cutoff)) {
  throw "FAIL: 90-day window check mismatch (stale=$staleTs, recent=$recentTs, cutoff=$cutoff)"
}
Write-Host "PASS [local]: Bundle generated with Ed25519 keys (stale outside 90d, recent inside 90d)." -ForegroundColor Green

if (-not $AllowMutateLedger) {
  Write-Host "`nDRY-RUN COMPLETE (live append-only DB untouched)." -ForegroundColor Yellow
  Write-Host "Because attestations and chamber_keys forbid DELETE, full write E2E requires -AllowMutateLedger." -ForegroundColor Yellow
  Write-Host "Run against a disposable DB/API stack with:" -ForegroundColor Gray
  Write-Host "  .\scripts\test_quarantine_90d.ps1 -ApiUrl <disposable-url> -AllowMutateLedger" -ForegroundColor Gray
  exit 0
}

# 1. Create test chamber & governance signer chamber + register keys
foreach ($ch in @($b.test_chamber, $b.gov_chamber)) {
  $chBody = @{
    chamber_id = $ch.chamber_id
    legal_name = $ch.legal_name
    seat_jurisdiction_iso2 = $ch.seat_jurisdiction_iso2
    years_operating = $ch.years_operating
    is_governance_signer = $ch.is_governance_signer
  } | ConvertTo-Json
  Invoke-RestMethod -Method Post -Uri "$ApiUrl/v1/chambers" -Headers $Headers -ContentType "application/json" -Body $chBody | Out-Null

  $kBody = @{
    key_id = $ch.key_id
    accreditation_epoch = 1
    public_key_b64url = $ch.public_key_b64url
    rotate_active = $false
  } | ConvertTo-Json
  Invoke-RestMethod -Method Post -Uri "$ApiUrl/v1/chambers/$($ch.chamber_id)/keys" -Headers $Headers -ContentType "application/json" -Body $kBody | Out-Null
}
Write-Host "PASS 1/6: Created test chamber ($($b.test_chamber.chamber_id)) and governance signer ($($b.gov_chamber.chamber_id))." -ForegroundColor Green

# 2. Ingest stale (120d) and recent (10d) attestations signed by test chamber
$staleRes = Invoke-HttpCheck -Method "Post" -Uri "$ApiUrl/v1/attestations" -Headers @{ "Content-Type" = "application/json" } -Body ($b.stale_att.attestation | ConvertTo-Json -Depth 10)
if ($staleRes.Status -ne 201) { throw "FAIL 2/6: stale attestation rejected ($($staleRes.Status)): $($staleRes.Body)" }
$recentRes = Invoke-HttpCheck -Method "Post" -Uri "$ApiUrl/v1/attestations" -Headers @{ "Content-Type" = "application/json" } -Body ($b.recent_att.attestation | ConvertTo-Json -Depth 10)
if ($recentRes.Status -ne 201) { throw "FAIL 2/6: recent attestation rejected ($($recentRes.Status)): $($recentRes.Body)" }
Write-Host "PASS 2/6: Ingested stale (seq #$($b.stale_att.seq_number)) and recent (seq #$($b.recent_att.seq_number)) attestations." -ForegroundColor Green

# 3. Adversarial: non-governance chamber trying ?governance_quarantine=true must get 403 GOVERNANCE_SIGNER_REQUIRED
$badGovRes = Invoke-HttpCheck -Method "Post" -Uri "$ApiUrl/v1/attestations?governance_quarantine=true" -Headers @{ "X-Admin-API-Key" = $AdminKey; "Content-Type" = "application/json" } -Body ($b.bad_signer_quarantine_att.attestation | ConvertTo-Json -Depth 10)
if ($badGovRes.Status -ne 403 -or $badGovRes.Body -notmatch "GOVERNANCE_SIGNER_REQUIRED") {
  throw "FAIL 3/6: Expected 403 GOVERNANCE_SIGNER_REQUIRED, got $($badGovRes.Status): $($badGovRes.Body)"
}
Write-Host "PASS 3/6: Non-governance quarantine attempt blocked (403 GOVERNANCE_SIGNER_REQUIRED)." -ForegroundColor Green

# 4. Revoke test chamber key permanently
$revBody = @{ reason = "E2E 90-day quarantine test revocation ($suffix)" } | ConvertTo-Json
$rev = Invoke-RestMethod -Method Post -Uri "$ApiUrl/v1/chambers/$($b.test_chamber.chamber_id)/keys/$($b.test_chamber.key_id)/revoke" -Headers $Headers -ContentType "application/json" -Body $revBody
if ($rev.status -ne "REVOKED") { throw "FAIL 4/6: Expected REVOKED key status, got $($rev.status)" }
Write-Host "PASS 4/6: Revoked chamber key $($b.test_chamber.key_id)." -ForegroundColor Green

# 5. Post-revocation signing attempt must fail with 403 KEY_NOT_ACTIVE
$postRevRes = Invoke-HttpCheck -Method "Post" -Uri "$ApiUrl/v1/attestations" -Headers @{ "Content-Type" = "application/json" } -Body ($b.post_revoke_att.attestation | ConvertTo-Json -Depth 10)
if ($postRevRes.Status -ne 403 -or $postRevRes.Body -notmatch "KEY_NOT_ACTIVE") {
  throw "FAIL 5/6: Expected 403 KEY_NOT_ACTIVE after revoke, got $($postRevRes.Status): $($postRevRes.Body)"
}
Write-Host "PASS 5/6: Post-revocation attestation blocked (403 KEY_NOT_ACTIVE)." -ForegroundColor Green

# 6. Quarantine only in-window (<90d) entry with neutral DISPUTED_EXECUTION signed by governance chamber
$govRes = Invoke-HttpCheck -Method "Post" -Uri "$ApiUrl/v1/attestations?governance_quarantine=true" -Headers @{ "X-Admin-API-Key" = $AdminKey; "Content-Type" = "application/json" } -Body ($b.gov_quarantine_att.attestation | ConvertTo-Json -Depth 10)
if ($govRes.Status -ne 201) { throw "FAIL 6/6: Governance quarantine rejected ($($govRes.Status)): $($govRes.Body)" }
$govObj = $govRes.Body | ConvertFrom-Json
if (-not $govObj.is_governance_quarantine -or $govObj.status -ne "DISPUTED_EXECUTION") {
  throw "FAIL 6/6: Unexpected quarantine response: $($govRes.Body)"
}

$afterLedger = Invoke-RestMethod -Method Get -Uri "$ApiUrl/v1/ledger/verify"
if (-not $afterLedger.valid) { throw "FAIL 6/6: Ledger invalid after quarantine!" }
if ([int]$afterLedger.historical_non_active_key_entries -lt 2) {
  throw "FAIL 6/6: Expected historical_non_active_key_entries >= 2, got $($afterLedger.historical_non_active_key_entries)"
}
Write-Host "PASS 6/6: 90d quarantine applied (seq #$($govObj.seq_number), DISPUTED_EXECUTION); ledger valid=$($afterLedger.valid), historical_non_active=$($afterLedger.historical_non_active_key_entries)." -ForegroundColor Green

if ($ClientApiKey) {
  $st = Invoke-RestMethod -Method Get -Uri "$ApiUrl/v1/status/$($entity.lei)" -Headers @{ "X-API-Key" = $ClientApiKey }
  if ($st.status -ne "DISPUTED_EXECUTION") {
    throw "FAIL status check: Expected DISPUTED_EXECUTION for $($entity.lei), got $($st.status)"
  }
  Write-Host "PASS [status]: Public Status API now reports DISPUTED_EXECUTION for $($entity.lei)." -ForegroundColor Green
}

Write-Host "`nAll 6 90-day quarantine E2E checks passed." -ForegroundColor Cyan