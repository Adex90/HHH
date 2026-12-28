param(
  [string]$EnvFile = "",
  [string]$ApiUrl = "http://localhost:8080",
  [switch]$SkipLiveCheck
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

$resolvedEnv = $EnvFile
if ([string]::IsNullOrWhiteSpace($resolvedEnv)) {
  if (Test-Path -LiteralPath ".env.prod") {
    $resolvedEnv = ".env.prod"
  } else {
    $resolvedEnv = ".env"
    Report "WARN" "No existe .env.prod; evaluando .env local (usa -EnvFile .env.prod antes del despliegue real)."
  }
}
Write-Host "Archivo de entorno: $resolvedEnv" -ForegroundColor Gray

# 1. Git tracking check
$trackedSensitive = @(git ls-files | Where-Object {
  (($_ -match '(^|/)\.env($|\.)') -and ($_ -notmatch '\.example$')) -or
  ($_ -match '\.(pem|key|p12|pfx|secret|enc|dump)$') -or
  ($_ -match '(^|/)backups/') -or
  ($_ -match '(_inspect\.txt|_errors\.txt)$')
})
if ($trackedSensitive.Count -eq 0) {
  Report "PASS" "Git no rastrea .env/.env.prod, llaves, respaldos ni logs de inspeccion."
} else {
  Report "FAIL" ("Archivos sensibles rastreados en Git: " + ($trackedSensitive -join ", "))
}

# 2. .gitignore check
if (Test-Path -LiteralPath ".gitignore") {
  $gi = Get-Content -LiteralPath ".gitignore" -Raw
  foreach ($rule in @(
    @{ Name = ".env"; Pattern = '(?m)^\s*\.env\s*$' },
    @{ Name = ".env.*"; Pattern = '(?m)^\s*\.env\.\*\s*$' },
    @{ Name = "*_inspect.txt"; Pattern = '_inspect\.txt' },
    @{ Name = "phase*_errors.txt"; Pattern = '_errors\.txt' },
    @{ Name = "backups/"; Pattern = '(?m)^\s*backups/\s*$' }
  )) {
    if ($gi -match $rule.Pattern) { Report "PASS" ".gitignore cubre $($rule.Name)" }
    else { Report "WARN" ".gitignore no cubre $($rule.Name)" }
  }
} else {
  Report "FAIL" "No existe .gitignore en la raiz del repositorio."
}

# 3. Revision de variables sin imprimir secretos
$envMap = @{}
$hasAllTls = $false
if (Test-Path -LiteralPath $resolvedEnv) {
  foreach ($line in (Get-Content -LiteralPath $resolvedEnv)) {
    if ($line -match '^\s*#' -or $line -notmatch '=') { continue }
    $parts = $line -split '=', 2
    $envMap[$parts[0].Trim()] = $parts[1].Trim().Trim('"').Trim("'")
  }

  if ($envMap.ContainsKey("ADMIN_API_KEY")) {
    $ak = $envMap["ADMIN_API_KEY"]
    if ($ak.Length -lt 32) {
      Report "FAIL" "ADMIN_API_KEY tiene menos de 32 caracteres ($($ak.Length))."
    } elseif ($ak -match '\s' -or $ak -match '(?i)(changeme|replace_with|password|secret|admin|example|default|test123)') {
      Report "FAIL" "ADMIN_API_KEY parece placeholder, debil o contiene espacios."
    } else {
      Report "PASS" "ADMIN_API_KEY presente ($($ak.Length) chars)."
    }
  } else {
    Report "FAIL" "Falta ADMIN_API_KEY en $resolvedEnv."
  }

  if ($envMap.ContainsKey("TAX_ID_PEPPER_HEX")) {
    $pep = $envMap["TAX_ID_PEPPER_HEX"]
    if ($pep -match '^[0-9a-fA-F]{64}$') {
      Report "PASS" "TAX_ID_PEPPER_HEX valido (64 hex chars / 32 bytes)."
    } else {
      Report "FAIL" "TAX_ID_PEPPER_HEX debe ser exactamente 64 caracteres hexadecimales."
    }
  } else {
    Report "FAIL" "Falta TAX_ID_PEPPER_HEX en $resolvedEnv."
  }

  if ($envMap.ContainsKey("POSTGRES_PASSWORD")) {
    $pg = $envMap["POSTGRES_PASSWORD"]
    if ($pg.Length -lt 16) {
      Report "FAIL" "POSTGRES_PASSWORD tiene menos de 16 caracteres ($($pg.Length))."
    } elseif ($pg -match '[@:/?#%&+=\s]') {
      Report "FAIL" "POSTGRES_PASSWORD tiene caracteres reservados de URL (@:/?#%&+= o espacio)."
    } elseif ($pg -match '(?i)(changeme|replace_with|postgres|password|secret|default|test1234)') {
      Report "FAIL" "POSTGRES_PASSWORD parece placeholder o debil."
    } else {
      Report "PASS" "POSTGRES_PASSWORD presente, >= 16 chars y URL-safe."
    }
  } else {
    Report "FAIL" "Falta POSTGRES_PASSWORD en $resolvedEnv."
  }

  if ($envMap.ContainsKey("DEMO_MODE") -and $envMap["DEMO_MODE"] -ieq "false") {
    Report "PASS" "DEMO_MODE=false."
  } else {
    $dm = if ($envMap.ContainsKey("DEMO_MODE")) { $envMap["DEMO_MODE"] } else { "<no definido>" }
    Report "WARN" "DEMO_MODE no esta fijado a false (actual: $dm)."
  }

  $tlsCount = 0
  foreach ($var in @("APP_DOMAIN", "API_DOMAIN", "ACME_EMAIL")) {
    if ($envMap.ContainsKey($var) -and -not [string]::IsNullOrWhiteSpace($envMap[$var])) {
      $val = $envMap[$var]
      $tlsCount++
      if ($val -match '(?i)(example\.com|tu-dominio\.com|yourdomain|replace_with)') {
        Report "WARN" "$var usa dominio/correo placeholder ($val)."
      } elseif ($var -eq "ACME_EMAIL" -and $val -notmatch '^[^@\s]+@[^@\s]+\.[^@\s]+$') {
        Report "FAIL" "ACME_EMAIL no tiene formato valido."
      } else {
        Report "PASS" "Variable TLS definida: $var."
      }
    } else {
      Report "WARN" "Variable TLS faltante en ${resolvedEnv}: $var."
    }
  }
  if ($tlsCount -eq 3) {
    $hasAllTls = $true
    if ($envMap["APP_DOMAIN"].ToLowerInvariant() -eq $envMap["API_DOMAIN"].ToLowerInvariant()) {
      Report "FAIL" "APP_DOMAIN y API_DOMAIN deben ser subdominios distintos."
    }
  }
} else {
  Report "FAIL" "No se encontro $resolvedEnv."
}

# 4. Docker Compose prod config & Caddyfile validation
$prevPref = $ErrorActionPreference
$ErrorActionPreference = "Continue"
$dcVer = (docker compose version 2>&1) -join " "
$ErrorActionPreference = $prevPref
if ($dcVer) {
  Report "PASS" "Docker Compose: $dcVer"
  if ($hasAllTls -and (Test-Path -LiteralPath "docker-compose.prod.yml")) {
    $prevPref = $ErrorActionPreference
    $ErrorActionPreference = "Continue"
    docker compose --env-file $resolvedEnv -f docker-compose.prod.yml config --quiet 2>&1 | Out-Null
    $rc = $LASTEXITCODE
    $ErrorActionPreference = $prevPref
    if ($rc -eq 0) { Report "PASS" "docker-compose.prod.yml valido con $resolvedEnv." }
    else { Report "FAIL" "docker-compose.prod.yml fallo 'config --quiet' con $resolvedEnv." }
  } else {
    Report "WARN" "Validacion de docker-compose.prod.yml omitida (faltan APP_DOMAIN/API_DOMAIN/ACME_EMAIL en $resolvedEnv)."
  }

  $prevPref = $ErrorActionPreference
  $ErrorActionPreference = "Continue"
  $caddyPath = (Resolve-Path -LiteralPath "deploy\Caddyfile").Path
  docker run --rm -e APP_DOMAIN=app.example.com -e API_DOMAIN=api.example.com -e ACME_EMAIL=ops@example.com -v "${caddyPath}:/etc/caddy/Caddyfile:ro" caddy:2-alpine caddy validate --config /etc/caddy/Caddyfile 2>&1 | Out-Null
  $crc = $LASTEXITCODE
  $ErrorActionPreference = $prevPref
  if ($crc -eq 0) { Report "PASS" "deploy/Caddyfile valido con caddy validate." }
  else { Report "FAIL" "deploy/Caddyfile fallo caddy validate (exit $crc)." }
} else {
  Report "WARN" "No se pudo consultar Docker Compose."
}

# 5. Puertos abiertos del stack local actual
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
        Report "WARN" "Stack local: '$svc' expone puertos ($ports). En prod usa docker-compose.prod.yml."
      } else {
        Report "PASS" "Servicio '$svc' publicado ($ports)."
      }
    } else {
      Report "PASS" "Servicio '$svc' sin exposicion en 0.0.0.0 ($ports)."
    }
  }
}

# 6. Estado del ledger
if (-not $SkipLiveCheck) {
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
}

Write-Host "`nResumen preflight -> FAIL: $fails | WARN: $warns" -ForegroundColor Cyan
if ($fails -gt 0) { exit 1 }
