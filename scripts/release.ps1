# Builds the exe that people get, into the folder `dist`. Run the checks of CLAUDE.md first.
$ErrorActionPreference = 'Stop'
Set-Location (Split-Path $PSScriptRoot)
$env:PATH = "$env:USERPROFILE\.cargo\bin;D:\DevTools\binutils;$env:PATH"
# Messages of errors name source files. They must not tell who built the exe and where.
$env:CARGO_ENCODED_RUSTFLAGS = @(
    "--remap-path-prefix=$env:USERPROFILE=~"
    "--remap-path-prefix=$PWD=bs-ip-scanner"
) -join [char]0x1f
cargo build --release -p bsip-app --offline
if ($LASTEXITCODE) { exit $LASTEXITCODE }
New-Item -ItemType Directory -Force dist | Out-Null
Copy-Item target\release\BSIPScanner.exe dist\BSIPScanner.exe -Force
$text = [Text.Encoding]::Latin1.GetString([IO.File]::ReadAllBytes("$PWD\dist\BSIPScanner.exe"))
if ($text.Contains("\$env:USERNAME\")) { throw 'The exe names the user who built it.' }
Get-FileHash dist\BSIPScanner.exe | Format-List

# The text that names the version, the size and the hash, and its signature. The app installs
# nothing without them.
$version = (Select-String Cargo.toml -Pattern '^version = "(.+)"').Matches[0].Groups[1].Value
$public = Get-Content crates\bsip-app\update-key.txt | Where-Object { $_ -match '^[0-9a-f]{128}$' }
$private = Join-Path $env:LOCALAPPDATA 'BS IP Scanner release\update-key.txt'
Remove-Item dist\BSIPScanner.txt, dist\BSIPScanner.sig -ErrorAction Ignore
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
$exe = Get-Item dist\BSIPScanner.exe
$about = "$version`n$($exe.Length)`n$((Get-FileHash $exe).Hash.ToLower())`n"
$signature = $key.SignData([Text.Encoding]::ASCII.GetBytes($about), 'SHA256')
[IO.File]::WriteAllText("$PWD\dist\BSIPScanner.txt", $about)
[IO.File]::WriteAllText("$PWD\dist\BSIPScanner.sig", [Convert]::ToHexString($signature).ToLower())
"Signed version $version. A release on GitHub needs the tag v$version and the three files in dist."
