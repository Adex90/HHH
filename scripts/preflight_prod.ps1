param(
  [string]$ApiUrl = "http://localhost:8080"
)

$ErrorActionPreference = "Stop"
$fails = 0
$warns = 0

function Report([string]$Level, [string]$Msg) {
  switch ($Level) {
    "PASS" { Write-Host "[PASS] $Msg" -ForegroundColor Green }
    "WARN" { Write-Host "[WARN] $Msg" -ForegroundColor Yellow; $script:warns++ }
    "FAIL" { Write-Host "[FAIL] $Msg" -ForegroundColor Red; $script:fails++ }
  }
}

Write-Host "=== Deontology Clearing Production Preflight ===" -ForegroundColor Cyan

# 1. Git tracking check (no secretos ni snapshots)
$trackedSensitive = @(git ls-files | Where-Object {
  $_ -match '(^|/)\.env($|\.)' -and $_ -notmatch '\.example$' -or
  $_ -match '\.(pem|key|p12|pfx)$' -or
  $_ -match '_inspect\.txt$'
})
if ($trackedSensitive.Count -eq 0) {
  Report "PASS" "Git no rastrea archivos .env, llaves privadas ni *_inspect.txt."
} else {
  Report "FAIL" ("Archivos sensibles rastreados en Git: " + ($trackedSensitive -join ", "))
}

# 2. .gitignore check
if (Test-Path -LiteralPath ".gitignore") {
  $gi = Get-Content -LiteralPath ".gitignore" -Raw
  if ($gi -match '(?m)^\s*\.env\s*$') { Report "PASS" ".gitignore incluye .env" }
  else { Report "WARN" ".gitignore no tiene una regla explicita para .env" }
  if ($gi -match '_inspect\.txt') { Report "PASS" ".gitignore incluye *_inspect.txt" }
  else { Report "WARN" ".gitignore no ignora *_inspect.txt (agrega *_inspect.txt antes de hacer git add)" }
} else {
  Report "WARN" "No existe .gitignore en la raiz del repositorio."
}

# 3. Revision de .env sin imprimir valores
if (Test-Path -LiteralPath ".env") {
  $envMap = @{}
  foreach ($line in (Get-Content -LiteralPath ".env")) {
    if ($line -match '^\s*#' -or $line -notmatch '=') { continue }
    $parts = $line -split '=', 2
    $envMap[$parts[0].Trim()] = $parts[1].Trim().Trim('"').Trim("'")
  }

  if ($envMap.ContainsKey("ADMIN_API_KEY")) {
    $ak = $envMap["ADMIN_API_KEY"]
    if ($ak.Length -lt 32) {
      Report "FAIL" "ADMIN_API_KEY tiene menos de 32 caracteres ($($ak.Length))."
    } elseif ($ak -match '(?i)(changeme|password|secret|admin|example|default|test123)') {
      Report "FAIL" "ADMIN_API_KEY parece un valor de ejemplo o debil."
    } else {
      Report "PASS" "ADMIN_API_KEY presente con longitud >= 32 ($($ak.Length) chars)."
    }
  } else {
    Report "FAIL" "Falta ADMIN_API_KEY en .env."
  }

  if ($envMap.ContainsKey("DEMO_MODE") -and $envMap["DEMO_MODE"] -ieq "false") {
    Report "PASS" "DEMO_MODE=false."
  } else {
    $dm = if ($envMap.ContainsKey("DEMO_MODE")) { $envMap["DEMO_MODE"] } else { "<no definido>" }
    Report "WARN" "DEMO_MODE no esta fijado a false (actual: $dm)."
  }

  foreach ($var in @("APP_DOMAIN", "API_DOMAIN", "ACME_EMAIL")) {
    if ($envMap.ContainsKey($var) -and -not [string]::IsNullOrWhiteSpace($envMap[$var])) {
      Report "PASS" "Variable TLS definida: $var."
    } else {
      Report "WARN" "Variable TLS faltante para deploy/Caddyfile: $var."
    }
  }

  foreach ($k in $envMap.Keys) {
    if ($k -match '(?i)(PASSWORD|SALT|SECRET)' -and $envMap[$k] -match '(?i)^(changeme|postgres|password|secret|dev|test|1234)') {
      Report "WARN" "La variable $k parece usar un valor por defecto/debil."
    }
  }
} else {
  Report "FAIL" "No se encontro .env en la raiz."
}

# 4. Docker Compose version y puertos expuestos
$prevPref = $ErrorActionPreference
$ErrorActionPreference = "Continue"
$dcVer = (docker compose version 2>&1) -join " "
$ErrorActionPreference = $prevPref
if ($dcVer) { Report "PASS" "Docker Compose: $dcVer" }
else { Report "WARN" "No se pudo consultar 'docker compose version'." }

$prevPref = $ErrorActionPreference
$ErrorActionPreference = "Continue"
$psLines = @(docker compose --profile full ps --format '{{.Service}}|{{.Ports}}' 2>$null)
$ErrorActionPreference = $prevPref
foreach ($row in $psLines) {
  if ($row -match '^([^|]+)\|(.*)$') {
    $svc = $Matches[1]
    $ports = $Matches[2]
    if ($ports -match '(0\.0\.0\.0|\[::\]):(\d+)->') {
      if ($svc -match 'postgres|^db$' -or $svc -eq 'deontology-api') {
        Report "WARN" "Servicio '$svc' expone puertos en todas las interfaces ($ports). Cerrar con override prod antes de salir a internet."
      } else {
        Report "PASS" "Servicio '$svc' publicado ($ports)."
      }
    } else {
      Report "PASS" "Servicio '$svc' sin exposicion abierta en 0.0.0.0 ($ports)."
    }
  }
}

# 5. Estado del ledger
try {
  $ledger = Invoke-RestMethod -Method Get -Uri "$ApiUrl/v1/ledger/verify" -TimeoutSec 5
  if ($ledger.valid) {
    Report "PASS" "Ledger valido ($($ledger.entries_checked) entradas)."
  } else {
    Report "FAIL" "Ledger reporta valid=False en $ApiUrl/v1/ledger/verify."
  }
} catch {
  Report "WARN" "No se pudo consultar $ApiUrl/v1/ledger/verify."
}

Write-Host "`nResumen preflight -> FAIL: $fails | WARN: $warns" -ForegroundColor Cyan
if ($fails -gt 0) { exit 1 }