<#
.SYNOPSIS
  Deontology Clearing - Reproducible Production-Mode Seeder (DEMO_MODE=false).
  Uses real authenticated admin API endpoints + ephemeral Ed25519 keys via dc_sign.
#>

param(
  [string]$ApiUrl = "http://localhost:8080",
  [string]$KeySuffix = "2026-seed",
  [switch]$TopUpReferenceData
)

$ErrorActionPreference = "Stop"

function Get-EnvValue([string]$Key) {
  $line = Get-Content -LiteralPath ".env" -ErrorAction Stop | Where-Object { $_ -match "^\s*$Key\s*=" } | Select-Object -First 1
  if (-not $line) { throw "Missing $Key in .env" }
  return ($line -split "=", 2)[1].Trim()
}

$AdminKey = Get-EnvValue "ADMIN_API_KEY"
$Headers = @{ "X-Admin-API-Key" = $AdminKey }

Write-Host "=== Deontology Clearing Production-Mode Seeder ===" -ForegroundColor Cyan

$ledger = Invoke-RestMethod -Method Get -Uri "$ApiUrl/v1/ledger/verify"
if ([int]$ledger.entries_checked -gt 0 -and -not $TopUpReferenceData) {
  Write-Host "Ledger already seeded ($($ledger.entries_checked) entries, valid=$($ledger.valid)). Skipping mutating steps." -ForegroundColor Yellow
  Write-Host "Pass -TopUpReferenceData to ensure reference chambers/entities exist without modifying attestations." -ForegroundColor Gray
  exit 0
}

# 1. Ensure 4 chambers (SG, CH, MX + GOV signer)
$existingChambers = @(Invoke-RestMethod -Method Get -Uri "$ApiUrl/v1/chambers")
$chamberSpecs = @(
  @{ chamber_id = "CHAMBER-SG-001"; legal_name = "Singapore Mercantile Arbitration Chamber"; seat_jurisdiction_iso2 = "SG"; years_operating = 12; is_governance_signer = $false },
  @{ chamber_id = "CHAMBER-CH-001"; legal_name = "Zurich Cross-Border Commercial Chamber";   seat_jurisdiction_iso2 = "CH"; years_operating = 18; is_governance_signer = $false },
  @{ chamber_id = "CHAMBER-MX-001"; legal_name = "Mexico Cross-Border Commercial Chamber";   seat_jurisdiction_iso2 = "MX"; years_operating = 10; is_governance_signer = $false },
  @{ chamber_id = "CHAMBER-GOV-001"; legal_name = "Deontology Registry Governance Council";  seat_jurisdiction_iso2 = "CH"; years_operating = 0;  is_governance_signer = $true }
)
foreach ($spec in $chamberSpecs) {
  if (-not ($existingChambers | Where-Object { $_.chamber_id -eq $spec.chamber_id })) {
    $body = $spec | ConvertTo-Json
    Invoke-RestMethod -Method Post -Uri "$ApiUrl/v1/chambers" -Headers $Headers -ContentType "application/json" -Body $body | Out-Null
    Write-Host "Created chamber: $($spec.chamber_id)" -ForegroundColor Green
  } else {
    Write-Host "Chamber exists: $($spec.chamber_id)" -ForegroundColor Gray
  }
}

# 2. Ensure 3 LEGAL_ENTITY records
$existingEntities = @(Invoke-RestMethod -Method Get -Uri "$ApiUrl/v1/entities" -Headers $Headers)
$entitySpecs = @(
  @{ entity_type = "LEGAL_ENTITY"; lei = "5493001KJTIIGC8Y1R12"; legal_name = "Alpha Industrial AG";          jurisdiction_iso2 = "CH"; tax_id = "CHE-123.456.789" },
  @{ entity_type = "LEGAL_ENTITY"; lei = "5493008H4K3J9L2M1N34"; legal_name = "Meridian Supply S.A. de C.V."; jurisdiction_iso2 = "MX"; tax_id = "MSU240115AB1" },
  @{ entity_type = "LEGAL_ENTITY"; lei = "5493007P2Q5R8S1T4U56"; legal_name = "Helios Logistics Pte. Ltd.";   jurisdiction_iso2 = "SG"; tax_id = "202012345K" }
)
$entitiesByLei = @{}
foreach ($e in $existingEntities) { $entitiesByLei[$e.lei] = $e }
foreach ($spec in $entitySpecs) {
  if (-not $entitiesByLei.ContainsKey($spec.lei)) {
    $body = $spec | ConvertTo-Json
    $created = Invoke-RestMethod -Method Post -Uri "$ApiUrl/v1/entities" -Headers $Headers -ContentType "application/json" -Body $body
    $entitiesByLei[$spec.lei] = $created
    Write-Host "Created entity: $($spec.legal_name) ($($spec.lei))" -ForegroundColor Green
  } else {
    Write-Host "Entity exists: $($spec.legal_name) ($($spec.lei))" -ForegroundColor Gray
  }
}

$alpha = $entitiesByLei["5493001KJTIIGC8Y1R12"]
$meridian = $entitiesByLei["5493008H4K3J9L2M1N34"]
$helios = $entitiesByLei["5493007P2Q5R8S1T4U56"]

# 3. Ensure 2 bilingual [X]/[Y]/[Z] contracts when empty
$existingContracts = @(Invoke-RestMethod -Method Get -Uri "$ApiUrl/v1/contracts" -Headers $Headers)
$optinHash = ""
if ($existingContracts.Count -eq 0) {
  $c1Body = @{
    client_entity_id = $alpha.id
    counterparty_entity_id = $helios.id
    chamber_id = "CHAMBER-SG-001"
    seat_jurisdiction_iso2 = "SG"
    language_code = "en"
    governing_law = "Singapore International Arbitration Act"
    currency_iso4217 = "USD"
    contract_value_usd = "250000.00"
    term_days = 90
    bond_pct = "0.2000"
    clearing_fee_rate = "0.00350"
    actuarial_fee_rate = "0.01000"
  } | ConvertTo-Json
  $c1 = Invoke-RestMethod -Method Post -Uri "$ApiUrl/v1/contracts" -Headers $Headers -ContentType "application/json" -Body $c1Body
  $optinHash = $c1.optin_clause_sha256
  $patchBody = @{ collateral_status = "COVERED" } | ConvertTo-Json
  Invoke-RestMethod -Method Patch -Uri "$ApiUrl/v1/contracts/$($c1.contract_id)/collateral" -Headers $Headers -ContentType "application/json" -Body $patchBody | Out-Null

  $c2Body = @{
    client_entity_id = $meridian.id
    counterparty_entity_id = $alpha.id
    chamber_id = "CHAMBER-CH-001"
    seat_jurisdiction_iso2 = "CH"
    language_code = "es"
    governing_law = "Codigo Suizo de Obligaciones / Ley de Derecho Internacional Privado"
    currency_iso4217 = "USD"
    contract_value_usd = "1200000.00"
    term_days = 180
    bond_pct = "0.2000"
    clearing_fee_rate = "0.00350"
    actuarial_fee_rate = "0.01000"
  } | ConvertTo-Json
  Invoke-RestMethod -Method Post -Uri "$ApiUrl/v1/contracts" -Headers $Headers -ContentType "application/json" -Body $c2Body | Out-Null
  Write-Host "Created 2 bilingual contracts (1 arb COVERED + 3 arb PENDING)." -ForegroundColor Green
} else {
  $optinHash = $existingContracts[0].optin_clause_sha256
  Write-Host "Contracts already exist ($($existingContracts.Count))." -ForegroundColor Gray
}

# 4. Ensure 1 active Layer 1 API client
$existingClients = @(Invoke-RestMethod -Method Get -Uri "$ApiUrl/v1/api-clients" -Headers $Headers)
if (@($existingClients | Where-Object { $_.active }).Count -eq 0) {
  $cliBody = @{
    entity_id = $alpha.id
    annual_base_fee_usd = "3000.00"
    included_queries_per_year = 100
    extra_query_fee_usd = "25.00"
  } | ConvertTo-Json
  $cli = Invoke-RestMethod -Method Post -Uri "$ApiUrl/v1/api-clients" -Headers $Headers -ContentType "application/json" -Body $cliBody
  Write-Host "Created Layer 1 API client: $($cli.api_client_id)" -ForegroundColor Green
  Write-Host "One-time API key (store securely, not saved to disk): $($cli.api_key)" -ForegroundColor Yellow
} else {
  Write-Host "Active Layer 1 API client already exists." -ForegroundColor Gray
}

# 5. Seed signed attestations ONLY when ledger is empty
if ([int]$ledger.entries_checked -gt 0) {
  Write-Host "Ledger already has $($ledger.entries_checked) attestations; skipping attestation seeding." -ForegroundColor Yellow
  exit 0
}

Write-Host "Building dc_sign helper..." -ForegroundColor Cyan
cargo build --quiet --bin dc_sign
if ($LASTEXITCODE -ne 0) { throw "Failed to build dc_sign" }

$dcSignBin = ".\target\debug\dc_sign.exe"
$genesis = ("0" * 64)
$bundleJson = & $dcSignBin seed `
  --prev-seq 0 `
  --prev-hash $genesis `
  --optin-hash $optinHash `
  --alpha-lei $alpha.lei --alpha-iso2 $alpha.jurisdiction_iso2 --alpha-tax-hash $alpha.tax_id_salted_sha256 `
  --meridian-lei $meridian.lei --meridian-iso2 $meridian.jurisdiction_iso2 --meridian-tax-hash $meridian.tax_id_salted_sha256 `
  --helios-lei $helios.lei --helios-iso2 $helios.jurisdiction_iso2 --helios-tax-hash $helios.tax_id_salted_sha256 `
  --key-suffix $KeySuffix
if ($LASTEXITCODE -ne 0) { throw "dc_sign seed failed" }
$bundle = $bundleJson | ConvertFrom-Json

foreach ($ch in $bundle.chambers) {
  $keyBody = @{
    key_id = $ch.key_id
    accreditation_epoch = 1
    public_key_b64url = $ch.public_key_b64url
    rotate_active = $false
  } | ConvertTo-Json
  Invoke-RestMethod -Method Post -Uri "$ApiUrl/v1/chambers/$($ch.chamber_id)/keys" -Headers $Headers -ContentType "application/json" -Body $keyBody | Out-Null
  Write-Host "Registered Ed25519 key: $($ch.key_id) ($($ch.chamber_id))" -ForegroundColor Green
}

foreach ($item in $bundle.attestations) {
  $attBody = $item.attestation | ConvertTo-Json -Depth 10
  $ing = Invoke-RestMethod -Method Post -Uri "$ApiUrl/v1/attestations" -ContentType "application/json" -Body $attBody
  Write-Host "Ingested seq #$($ing.seq_number): $($item.label) ($($ing.entry_id))" -ForegroundColor Green
}

$finalLedger = Invoke-RestMethod -Method Get -Uri "$ApiUrl/v1/ledger/verify"
if (-not $finalLedger.valid) {
  throw "Post-seed ledger verification failed!"
}
Write-Host "`nSeed completed: $($finalLedger.entries_checked) attestations, valid=$($finalLedger.valid)." -ForegroundColor Cyan