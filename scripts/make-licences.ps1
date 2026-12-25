# Writes THIRD-PARTY.txt: the licences of everything that is inside the exe. Run it again after
# Cargo.lock changed. Reads only what is on this computer.
param([string]$Out = "$PSScriptRoot\..\THIRD-PARTY.txt")
$ErrorActionPreference = 'Stop'
Set-Location (Split-Path $PSScriptRoot)
$env:PATH = "$env:USERPROFILE\.cargo\bin;$env:PATH"
$target = 'x86_64-pc-windows-gnu'

$used = cargo tree --offline --locked -p bsip-app -e normal --target $target --prefix none -f '{p}' |
    ForEach-Object { ($_ -split ' ')[0, 1] -join ' ' } | Sort-Object -Unique
if ($LASTEXITCODE) { throw 'cargo tree failed.' }
$all = cargo metadata --offline --locked --format-version 1 --filter-platform $target | ConvertFrom-Json
$crates = $all.packages | Where-Object { $_.source -and $used -contains "$($_.name) v$($_.version)" }

function Read-Licence([string]$path) {
    ([IO.File]::ReadAllText($path) -replace "`r", '' -replace '[ \t]+(?=\n)', '').Trim()
}
function Get-Sources([string]$name, [string]$file) {
    $crate = $all.packages | Where-Object name -eq $name | Select-Object -First 1
    if (-not $crate) { throw "The crate $name is not used any more: change this script." }
    Join-Path (Split-Path $crate.manifest_path) $file
}
# For crates that come without the text of their licence.
$sysroot = (rustc --print sysroot).Trim()
$general = [ordered]@{
    'Apache-2.0' = Read-Licence "$sysroot\share\doc\clippy\LICENSE-APACHE"
    'BSL-1.0'    = Read-Licence (Get-Sources 'error-code' 'LICENSE')
}

# The same text is written once, below the names of all that use it.
$texts = [ordered]@{}
function Add-Licence([string]$name, [string]$text) {
    if (-not $texts.Contains($text)) { $texts[$text] = [Collections.Generic.List[string]]::new() }
    $texts[$text].Add($name)
}
Add-Licence 'Icons: Lucide (https://lucide.dev)' (Read-Licence 'docs\licences\lucide.txt')
foreach ($font in Get-ChildItem (Get-Sources 'epaint_default_fonts' 'fonts') -Filter *.txt) {
    $name = switch ($font.Name) {
        'Hack-Regular.txt' { 'Font: Hack' }
        'OFL.txt' { 'Font: Noto Emoji' }
        'UFL.txt' { 'Font: Ubuntu Light' }
        'emoji-icon-font-mit-license.txt' { 'Font: emoji-icon-font' }
        default { throw "Whose licence is $($font.Name)?" }
    }
    Add-Licence $name (Read-Licence $font.FullName)
}
Add-Licence 'The Rust standard library (https://www.rust-lang.org), used under the Apache licence' $general['Apache-2.0']
Add-Licence 'The runtime of GCC and MinGW-w64, used under the GCC Runtime Library Exception' (
    Read-Licence "$sysroot\share\doc\COPYING.RUNTIME")

foreach ($crate in $crates | Sort-Object name, version) {
    $files = @(Get-ChildItem (Split-Path $crate.manifest_path) -File |
        Where-Object Name -match '^(licen[sc]e|copying|notice|unlicense)' | Sort-Object Name)
    # Of several licences to choose from, the short one is enough.
    $short = @($files | Where-Object Name -match 'MIT')
    if ($short -and $crate.license -notmatch 'AND') { $files = $short }
    $name = "$($crate.name) $($crate.version) ($($crate.license))"
    foreach ($file in $files) { Add-Licence $name (Read-Licence $file.FullName) }
    if (-not $files) {
        $kind = $general.Keys | Where-Object { $crate.license.Contains($_) } | Select-Object -First 1
        if (-not $kind) { throw "No text for the licence of $name." }
        Add-Licence $name $general[$kind]
    }
}

$line = '=' * 80
$text = [Text.StringBuilder]::new()
[void]$text.Append(@"
BS IP Scanner contains the work of others, under the licences below.

The names of the makers of network cards come from the public registry of the IEEE
(https://standards-oui.ieee.org). SQLite is not inside: the one of Windows is used.
The file of known weaknesses, which is loaded only when the user asks for it, is made from the
National Vulnerability Database (https://nvd.nist.gov) and the list of known exploited
vulnerabilities of CISA. This product uses data from the NVD API but is not endorsed or certified
by the NVD.

"@.Replace("`r", ''))
foreach ($entry in $texts.GetEnumerator()) {
    [void]$text.Append("`n$line`n$($entry.Value -join "`n")`n$line`n`n$($entry.Key)`n")
}
[IO.File]::WriteAllText([IO.Path]::GetFullPath($Out, "$PWD"), $text.ToString())
"$(@($crates).Count) crates, $($texts.Count) texts, $([int]($text.Length / 1KB)) KB"
