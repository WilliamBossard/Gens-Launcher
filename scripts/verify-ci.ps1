<#
.SYNOPSIS
    Exécute localement sous Windows l'équivalent complet de la CI GitHub Actions (.github/workflows/ci.yml).
#>
param(
    [switch]$SkipCargoAudit,
    [switch]$SkipNpmAudit
)

$ErrorActionPreference = "Stop"
$RepoRoot = Resolve-Path (Join-Path $PSScriptRoot "..")

function Invoke-Step {
    param([string]$Title, [scriptblock]$Action)
    Write-Host "`n=== $Title ===" -ForegroundColor Cyan
    & $Action
    if ($LASTEXITCODE -ne 0) {
        Write-Error "Échec à l'étape : $Title (exit $LASTEXITCODE)"
        exit $LASTEXITCODE
    }
}

# Charge l'environnement MSVC (link.exe + Windows SDK) si absent du PATH
if (-not (Get-Command link.exe -ErrorAction SilentlyContinue)) {
    $vcvars = Get-ChildItem "C:\Program Files\Microsoft Visual Studio", "C:\Program Files (x86)\Microsoft Visual Studio" `
        -Recurse -Filter "vcvars64.bat" -ErrorAction SilentlyContinue | Select-Object -First 1
    if ($vcvars) {
        Write-Host "Chargement de l'environnement MSVC : $($vcvars.FullName)" -ForegroundColor DarkGray
        $envDump = cmd /c "`"$($vcvars.FullName)`" >nul && set"
        foreach ($line in $envDump) {
            if ($line -match '^([^=]+)=(.*)$') {
                [Environment]::SetEnvironmentVariable($matches[1], $matches[2], "Process")
            }
        }
    }
}

Push-Location $RepoRoot
try {
    Invoke-Step "Rust : cargo fmt --check" {
        Push-Location src-tauri
        try { cargo fmt --check } finally { Pop-Location }
    }

    Invoke-Step "Rust : cargo clippy --all-targets -- -D warnings" {
        Push-Location src-tauri
        try { cargo clippy --all-targets -- -D warnings } finally { Pop-Location }
    }

    Invoke-Step "Rust : cargo test" {
        Push-Location src-tauri
        try { cargo test } finally { Pop-Location }
    }

    Invoke-Step "Frontend : Biome lint" {
        Push-Location frontend
        try { npm run lint } finally { Pop-Location }
    }

    Invoke-Step "Frontend : TypeScript typecheck" {
        Push-Location frontend
        try { npm run typecheck } finally { Pop-Location }
    }

    Invoke-Step "Frontend : Vite build" {
        Push-Location frontend
        try { npm run build } finally { Pop-Location }
    }

    Invoke-Step "Frontend : Vérification des partiels HTML dans dist/index.html" {
        $html = Get-Content -Raw "frontend\dist\index.html"
        if ($html.Contains("@include") -or -not $html.Contains('id="modal-settings"')) {
            Write-Error "Partiels HTML non résolus dans frontend/dist/index.html"
            exit 1
        }
    }

    if (-not $SkipNpmAudit) {
        Invoke-Step "Frontend : npm audit (--omit=dev --audit-level=high)" {
            Push-Location frontend
            try { npm audit --omit=dev --audit-level=high } finally { Pop-Location }
        }
    }

    Invoke-Step "Tests de contrat & E2E Node" {
        node --test tests/ipc-contract.test.mjs tests/frontend-e2e.test.mjs tests/horizon-contract.test.mjs
    }

    if (-not $SkipCargoAudit -and (Get-Command cargo-audit -ErrorAction SilentlyContinue)) {
        Invoke-Step "Sécurité Rust : cargo audit" {
            Push-Location src-tauri
            try { cargo audit } finally { Pop-Location }
        }
    } elseif (-not $SkipCargoAudit) {
        Write-Host "`n[INFO] cargo-audit non installé (ignoré). Installez-le avec : cargo install cargo-audit" -ForegroundColor Yellow
    }

    Write-Host "`nToutes les vérifications CI sont passées avec succès !" -ForegroundColor Green
} finally {
    Pop-Location
}
