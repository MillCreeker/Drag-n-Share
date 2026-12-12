# Creates the root .env with random local dev secrets (read by docker-compose.yml). Keeps an existing .env.
$ErrorActionPreference = 'Stop'
$path = Join-Path $PSScriptRoot '.env'

if (Test-Path $path) {
    Write-Host '.env already exists, nothing to do.'
    exit 0
}

function New-Secret([int]$length) {
    $chars = [char[]]'ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789'
    $bytes = New-Object byte[] $length
    [System.Security.Cryptography.RandomNumberGenerator]::Create().GetBytes($bytes)
    -join ($bytes | ForEach-Object { $chars[$_ % $chars.Length] })
}

$content = "DATABASE_PASSWORD=$(New-Secret 32)`nJWT_KEY=$(New-Secret 48)`n"
[System.IO.File]::WriteAllText($path, $content, (New-Object System.Text.UTF8Encoding $false))
Write-Host 'Created .env'
