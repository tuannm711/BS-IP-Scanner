# Makes the key that new versions are signed with. The owner runs this once, in their own terminal.
#
# The private key stays on this computer, encrypted by Windows for this user, outside the repository.
# A copy with a password goes to the file that you name: keep it somewhere else. Without the key no
# app that is already installed accepts an update any more.
param([Parameter(Mandatory)][string]$Copy)
$ErrorActionPreference = 'Stop'
if ($PSVersionTable.PSVersion.Major -lt 7) { throw 'Please use PowerShell 7 (pwsh).' }
$repository = Split-Path $PSScriptRoot
$folder = Join-Path $env:LOCALAPPDATA 'BS IP Scanner release'
$private = Join-Path $folder 'update-key.txt'
$Copy = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($Copy)
if (Test-Path $private) { throw "There is a key already: $private" }
if (Test-Path $Copy) { throw "This file exists already: $Copy" }
if ($Copy.StartsWith($repository, 'OrdinalIgnoreCase')) { throw 'Not in the repository, please.' }

$password = Read-Host 'A password for the copy (12 letters or more)' -AsSecureString
$again = Read-Host 'The same again' -AsSecureString
$plain = ConvertFrom-SecureString $password -AsPlainText
if ($plain.Length -lt 12) { throw 'The password is too short.' }
if ($plain -cne (ConvertFrom-SecureString $again -AsPlainText)) { throw 'They are different.' }

$key = [Security.Cryptography.ECDsa]::Create([Security.Cryptography.ECCurve+NamedCurves]::nistP256)
$how = [Security.Cryptography.PbeParameters]::new('Aes256Cbc', 'SHA256', 600000)
$key.ExportEncryptedPkcs8PrivateKeyPem($plain, $how) | Set-Content $Copy
New-Item -ItemType Directory -Force $folder | Out-Null
$text = [Convert]::ToBase64String($key.ExportPkcs8PrivateKey())
ConvertTo-SecureString $text -AsPlainText -Force | ConvertFrom-SecureString | Set-Content $private

$point = $key.ExportParameters($false).Q
$public = [Convert]::ToHexString($point.X + $point.Y).ToLower()
$file = Join-Path $repository 'crates/bsip-app/update-key.txt'
$remarks = @(Get-Content $file | Where-Object { $_.StartsWith('#') })
[IO.File]::WriteAllText($file, (($remarks + $public) -join "`n") + "`n")
"The public key is in $file. Commit it, then run scripts/release.ps1."
"The copy of the private key is $Copy. Keep it and its password in two safe places."
