param(
  [Parameter(Mandatory = $true)][string]$AppDomain,
  [Parameter(Mandatory = $true)][string]$ApiDomain,
  [string]$SampleLei = "",
  [string]$SampleEntryId = ""
)

$ErrorActionPreference = "Stop"
$fails = 0

function Invoke-RawHttp([string]$Method, [string]$Url, [string]$Body = "") {
  $params = @{
    Method          = $Method
    Uri             = $Url
    UseBasicParsing = $true
    TimeoutSec      = 15
  }
  if ($Body -ne "") {
    $params.ContentType = "application/json"
    $params.Body = $Body
  }
  try {
    $r = Invoke-WebRequest @params
    return @{ Code = [int]$r.StatusCode; Headers = $r.Headers; Content = $r.Content }
  } catch {
    $resp = $_.Exception.Response
    if (-not $resp) { return @{ Code = 0; Headers = @{}; Content = $_.Exception.Message } }
    $sr = New-Object System.IO.StreamReader($resp.GetResponseStream())
    try { $text = $sr.ReadToEnd() } finally { $sr.Close() }
    return @{ Code = [int]$resp.StatusCode; Headers = $resp.Headers; Content = $text }
  }
}

function Assert-Check([string]$Name, [bool]$Ok, [string]$Detail) {
  if ($Ok) {
    Write-Host "[PASS] $Name ($Detail)" -ForegroundColor Green
  } else {
    Write-Host "[FAIL] $Name ($Detail)" -ForegroundColor Red
    $script:fails++
  }
}

Write-Host "=== Deontology Clearing Post-TLS Smoke Tests ===" -ForegroundColor Cyan

$r1 = Invoke-RawHttp "GET" "https://$AppDomain/"
$hsts = [string]$r1.Headers["Strict-Transport-Security"]
Assert-Check "APP / responde 200 + HSTS" (($r1.Code -eq 200) -and ($hsts -match "max-age=")) "HTTP $($r1.Code), HSTS=$hsts"

$r2 = Invoke-RawHttp "GET" "https://$ApiDomain/health"
Assert-Check "API /health responde 200" ($r2.Code -eq 200) "HTTP $($r2.Code)"

$r3 = Invoke-RawHttp "GET" "https://$ApiDomain/v1/ledger/verify"
$ledgerOk = $false
$entries = "?"
if ($r3.Code -eq 200) {
  $obj = $r3.Content | ConvertFrom-Json
  $ledgerOk = [bool]$obj.valid
  $entries = [string]$obj.entries_checked
}
Assert-Check "API /v1/ledger/verify valid=true" $ledgerOk "HTTP $($r3.Code), entries=$entries"

$r4 = Invoke-RawHttp "GET" "https://$ApiDomain/v1/chambers"
Assert-Check "API /v1/chambers accesible" ($r4.Code -eq 200) "HTTP $($r4.Code)"

$r5 = Invoke-RawHttp "GET" "https://$ApiDomain/v1/schema"
Assert-Check "API /v1/schema accesible" ($r5.Code -eq 200) "HTTP $($r5.Code)"

$r6 = Invoke-RawHttp "POST" "https://$ApiDomain/v1/entities" "{}"
Assert-Check "API admin bloqueado (POST /v1/entities -> 404)" ($r6.Code -eq 404) "HTTP $($r6.Code)"

$r7 = Invoke-RawHttp "POST" "https://$ApiDomain/v1/attestations?governance_quarantine=true" "{}"
Assert-Check "API quarantine bloqueado (403)" ($r7.Code -eq 403) "HTTP $($r7.Code)"

$r8 = Invoke-RawHttp "GET" "https://$AppDomain/api/backend/v1/contracts"
Assert-Check "BFF /v1/contracts sin key bloqueado (401)" ($r8.Code -eq 401) "HTTP $($r8.Code)"

if ($SampleLei) {
  $r9 = Invoke-RawHttp "GET" "https://$ApiDomain/v1/status/$SampleLei"
  Assert-Check "API /v1/status/$SampleLei accesible" ($r9.Code -eq 200) "HTTP $($r9.Code)"
}
if ($SampleEntryId) {
  $r10 = Invoke-RawHttp "GET" "https://$ApiDomain/v1/proofs/$SampleEntryId"
  Assert-Check "API /v1/proofs/$SampleEntryId accesible" ($r10.Code -eq 200) "HTTP $($r10.Code)"
}

Write-Host "`nResumen smoke prod -> FAIL: $fails" -ForegroundColor Cyan
if ($fails -gt 0) { exit 1 }
