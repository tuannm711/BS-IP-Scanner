# Writes winsqlite3\winsqlite3.def and winsqlite3\libsqlite3.a, which let rusqlite link the SQLite
# that is part of Windows. Needs dlltool on the PATH. Run it again only to pick up new functions.
param([string]$Out = "$PSScriptRoot\..\winsqlite3")
$ErrorActionPreference = 'Stop'

$dll = [IO.File]::ReadAllBytes("$env:SystemRoot\System32\winsqlite3.dll")
function Read-Number([int]$at) { [BitConverter]::ToInt32($dll, $at) }
$pe = Read-Number 0x3C
$sections = [BitConverter]::ToUInt16($dll, $pe + 6)
$table = $pe + 24 + [BitConverter]::ToUInt16($dll, $pe + 20)
# Turns an address in memory into a position in the file.
function Get-Position([int]$address) {
    for ($i = 0; $i -lt $sections; $i++) {
        $s = $table + 40 * $i
        $start = Read-Number ($s + 12)
        if ($address -ge $start -and $address -lt $start + (Read-Number ($s + 16))) {
            return $address - $start + (Read-Number ($s + 20))
        }
    }
    throw "Address $address is in no section."
}
$exports = Get-Position (Read-Number ($pe + 24 + 112))
$names = Get-Position (Read-Number ($exports + 32))
$list = for ($i = 0; $i -lt (Read-Number ($exports + 24)); $i++) {
    $start = Get-Position (Read-Number ($names + 4 * $i))
    [Text.Encoding]::ASCII.GetString($dll, $start, [Array]::IndexOf($dll, [byte]0, $start) - $start)
}
$list = @($list | Where-Object { $_ -like 'sqlite3_*' })
if ($list.Count -eq 0) { throw 'No SQLite functions found.' }

New-Item -ItemType Directory -Force $Out | Out-Null
$lines = @('LIBRARY winsqlite3.dll', 'EXPORTS') + ($list | ForEach-Object { "    $_" })
[IO.File]::WriteAllText("$Out\winsqlite3.def", ($lines -join "`n") + "`n")
# From inside the folder, because dlltool writes the names it is given into the library.
Push-Location $Out
try { dlltool -d winsqlite3.def -l libsqlite3.a } finally { Pop-Location }
if ($LASTEXITCODE) { throw 'dlltool failed.' }
"$($list.Count) functions"
