# Writes crates/bsip-core/data/oui.tsv from the public IEEE registry.
#   .\scripts\update-oui.ps1                  downloads the three lists (about 5 MB)
#   .\scripts\update-oui.ps1 -From C:\lists   uses oui.csv, mam.csv and oui36.csv in that folder
param([string]$From, [string]$Out = "$PSScriptRoot\..\crates\bsip-core\data\oui.tsv")
$ErrorActionPreference = 'Stop'

$lists = [ordered]@{ 'oui.csv' = 'oui/oui.csv'; 'mam.csv' = 'oui28/mam.csv'; 'oui36.csv' = 'oui36/oui36.csv' }
$temp = $null
if (-not $From) {
    $temp = Join-Path ([IO.Path]::GetTempPath()) "bsip-oui-$PID"
    New-Item -ItemType Directory -Path $temp | Out-Null
    foreach ($name in $lists.Keys) {
        Invoke-WebRequest "https://standards-oui.ieee.org/$($lists[$name])" -OutFile (Join-Path $temp $name)
    }
    $From = $temp
}
try {
    $rows = [Collections.Generic.SortedDictionary[string, string]]::new([StringComparer]::Ordinal)
    foreach ($name in $lists.Keys) {
        foreach ($row in Import-Csv (Join-Path $From $name) -Encoding utf8) {
            $prefix = $row.Assignment.Trim().ToUpperInvariant()
            $vendor = ($row.'Organization Name' -replace '\s+', ' ').Trim()
            if ($prefix -match '^([0-9A-F]{6}|[0-9A-F]{7}|[0-9A-F]{9})$' -and $vendor -and $vendor -ne 'Private') {
                $rows[$prefix] = $vendor
            }
        }
    }
    if ($rows.Count -eq 0) { throw 'No vendors found; the old table is kept.' }
    $text = [Text.StringBuilder]::new()
    foreach ($row in $rows.GetEnumerator()) { [void]$text.Append("$($row.Key)`t$($row.Value)`n") }
    [IO.File]::WriteAllText([IO.Path]::GetFullPath($Out), $text.ToString())
    "$($rows.Count) vendors written to $([IO.Path]::GetFullPath($Out))"
} finally {
    if ($temp) { Remove-Item -Recurse -Force $temp }
}
