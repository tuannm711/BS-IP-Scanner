# Used by the other scripts: signs what the app must be able to trust.

# The signature of a text as hex, or nothing with a warning when there is no key.
function Get-Signature([string]$Text) {
    $file = Join-Path $PSScriptRoot '..\crates\bsip-app\update-key.txt'
    $public = Get-Content $file | Where-Object { $_ -match '^[0-9a-f]{128}$' }
    $private = Join-Path $env:LOCALAPPDATA 'BS IP Scanner release\update-key.txt'
    if (-not $public -or -not (Test-Path $private)) {
        Write-Warning 'Not signed: there is no key. See scripts/new-update-key.ps1.'
        return
    }
    $key = [Security.Cryptography.ECDsa]::Create()
    $secret = Get-Content $private | ConvertTo-SecureString | ConvertFrom-SecureString -AsPlainText
    $key.ImportPkcs8PrivateKey([Convert]::FromBase64String($secret), [ref]$null)
    $point = $key.ExportParameters($false).Q
    if ([Convert]::ToHexString($point.X + $point.Y) -ne $public) {
        throw 'The private key does not belong to the public key in the repository.'
    }
    $signature = $key.SignData([Text.Encoding]::ASCII.GetBytes($Text), 'SHA256')
    [Convert]::ToHexString($signature).ToLower()
}
