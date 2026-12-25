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
Remove-Item dist\BSIPScanner.txt, dist\BSIPScanner.sig -ErrorAction Ignore
$exe = Get-Item dist\BSIPScanner.exe
$about = "$version`n$($exe.Length)`n$((Get-FileHash $exe).Hash.ToLower())`n"
. $PSScriptRoot\signing.ps1
$signature = Get-Signature $about
if (-not $signature) { return }
[IO.File]::WriteAllText("$PWD\dist\BSIPScanner.txt", $about)
[IO.File]::WriteAllText("$PWD\dist\BSIPScanner.sig", $signature)
"Signed version $version. A release on GitHub needs the tag v$version and the three files in dist."
