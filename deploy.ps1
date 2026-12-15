<#
.SYNOPSIS
    One-step deploy from Windows: commit and push your changes, then run deploy.sh.

.EXAMPLE
    .\deploy.ps1            # deploy to PROD
    .\deploy.ps1 -DryRun    # build only, push nothing
    .\deploy.ps1 dev        # deploy to DEV (on hold)
#>
param(
    [ValidateSet('prod', 'dev')]
    [string]$Target = 'prod',
    [switch]$DryRun
)

Set-Location $PSScriptRoot

function Fail($message) {
    Write-Host "`n$message" -ForegroundColor Red
    exit 1
}

# deploy.sh needs Git Bash; C:\Windows\System32\bash.exe would be WSL instead.
$bash = Join-Path $env:ProgramFiles 'Git\bin\bash.exe'
if (-not (Test-Path $bash)) { Fail "Git Bash not found at $bash. Install Git for Windows." }

cmd /c "docker info >nul 2>&1"
if ($LASTEXITCODE -ne 0) { Fail 'Docker is not running. Start Docker Desktop and try again.' }

Write-Host "==> Changes in your working copy" -ForegroundColor Cyan
$changes = git status --porcelain
if ($changes) {
    git --no-pager status --short
    if ($DryRun) {
        Write-Host 'Dry run: changes are not committed.' -ForegroundColor Yellow
    } else {
        $message = Read-Host "`nCommit message for these changes (empty = cancel)"
        if (-not $message) { Fail 'Cancelled. Nothing was committed or deployed.' }
        git add -A
        git commit -m $message
        if ($LASTEXITCODE -ne 0) { Fail 'git commit failed.' }
    }
} else {
    Write-Host 'Nothing to commit.'
}

if (-not $DryRun) {
    Write-Host "`n==> Pushing to GitHub" -ForegroundColor Cyan
    git push
    if ($LASTEXITCODE -ne 0) { Fail 'git push failed. Run "git pull" first if GitHub has newer commits.' }
}

Write-Host "`n==> Building and deploying to $Target" -ForegroundColor Cyan
$arguments = @('./deploy.sh', $Target)
if ($DryRun) { $arguments += '--dry-run' }
& $bash @arguments
if ($LASTEXITCODE -ne 0) { Fail 'Deploy failed (see output above).' }
