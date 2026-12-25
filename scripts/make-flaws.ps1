# Makes the file of known weaknesses that the app compares versions with: dist\BSIPFlaws.dat, and
# dist\BSIPFlaws.txt with its day, size, hash and signature.
#   .\scripts\make-flaws.ps1                 downloads the lists of NIST and CISA (a few hundred MB)
#   .\scripts\make-flaws.ps1 -From C:\lists  uses the lists in that folder
#   .\scripts\make-flaws.ps1 -Keep C:\lists  downloads them into that folder and keeps them
#
# The lists: nvdcve-2.0-<year>.json.gz of https://nvd.nist.gov/vuln/data-feeds, one for every year
# from 2002, and known_exploited_vulnerabilities.json, which CISA also publishes on GitHub.
# The form of the result is described in crates/bsip-core/src/security/known.rs.
param([string]$From, [string]$Keep, [string]$Out = "$PSScriptRoot\..\dist")
$ErrorActionPreference = 'Stop'
$ProgressPreference = 'SilentlyContinue'
if ($PSVersionTable.PSVersion.Major -lt 7) { throw 'Please use PowerShell 7 (pwsh).' }
if ($From -and $Keep) { throw 'Either -From or -Keep, please.' }

# maker:product as NIST calls it = the name in the app, letters and digits only (product.rs).
$programs = @'
openbsd:openssh=openssh
dropbear_ssh_project:dropbear_ssh=dropbear
matt_johnston:dropbear_ssh_server=dropbear
mikrotik:routeros=mikrotikrouteros
libssh:libssh=libssh
apache:tomcat=tomcat
apache:http_server=apache
f5:nginx=nginx
f5:nginx_open_source=nginx
nginx:nginx=nginx
igor_sysoev:nginx=nginx
lighttpd:lighttpd=lighttpd
microsoft:internet_information_server=iis
microsoft:internet_information_services=iis
openssl:openssl=openssl
php:php=php
embedthis:goahead=goahead
acme:mini_httpd=minihttpd
acme:mini-httpd=minihttpd
acme:thttpd=thttpd
acme:micro_httpd=microhttpd
boa:boa=boa
allegrosoft:rompager=rompager
eclipse:jetty=jetty
mortbay:jetty=jetty
vsftpd_project:vsftpd=vsftpd
beasts:vsftpd=vsftpd
proftpd:proftpd=proftpd
proftpd_project:proftpd=proftpd
pureftpd:pure-ftpd=pureftpd
filezilla-project:filezilla_server=filezillaserver
solarwinds:serv-u=servu
solarwinds:serv-u_file_server=servu
exim:exim=exim
postfix:postfix=postfix
sendmail:sendmail=sendmail
dovecot:dovecot=dovecot
mariadb:mariadb=mariadb
oracle:mysql=mysql
oracle:mysql_server=mysql
mysql:mysql=mysql
redis:redis=redis
redislabs:redis=redis
synology:diskstation_manager=synologydsm
'@

# Makers whose devices are looked up by model. NIST calls their software "<model>_firmware".
$makers = @'
amcrest apc arubanetworks asus axis bosch brother buffalo buffalotech canon cisco commscope
dahuasecurity d-link dlink draytek edimax engeniustech epson ezviz fortinet foscam grandstream h3c
hanwhavision hikvision hp huawei imoulife konicaminolta kyocera lexmark linksys lorextechnology
mercusys mi mikrotik moxa netgear oki peplink qnap reolink ricoh ruckuswireless ruijie
ruijienetworks samsung sonicwall synology teltonika-networks tenda tendacn tiandy totolink tp-link
trendnet ubnt ui uniview vivotek westerndigital xerox yealink zte zyxel
'@

# What NIST does not write in a way that can be compared: product|range|number. Points and
# meaning still come from the lists. Hikvision counts by the day of the build.
$extra = @'
hikvision|<210628|CVE-2021-36260
hikvision|>=140721,<=160530|CVE-2017-7921
'@

# PowerShell would need hours for a million parts of JSON.
Add-Type -TypeDefinition @'
using System;
using System.Collections.Generic;
using System.IO;
using System.IO.Compression;
using System.Linq;
using System.Text;
using System.Text.Json;
using System.Text.RegularExpressions;

public class Flaws {
    readonly Dictionary<string, string> programs = new();
    readonly HashSet<string> makers;
    readonly HashSet<string> exploited = new();
    readonly ILookup<string, string[]> extra;
    readonly HashSet<string> done = new();
    readonly SortedDictionary<string, SortedSet<string>> products = new(StringComparer.Ordinal);
    public int Lines => products.Values.Sum(p => p.Count);
    public int Products => products.Count;
    public int Exploited => exploited.Count;
    public IEnumerable<string> Missing =>
        extra.SelectMany(g => g).Where(e => !done.Contains(e[2])).Select(e => e[2]);

    static string[] Words(string text) =>
        text.Split((char[])null, StringSplitOptions.RemoveEmptyEntries);

    public Flaws(string programs, string makers, string extra) {
        foreach (var line in Words(programs)) {
            var at = line.IndexOf('=');
            this.programs.Add(line[..at], line[(at + 1)..]);
        }
        this.makers = new(Words(makers));
        this.extra = Words(extra).Select(l => l.Split('|')).ToLookup(e => e[2]);
    }

    static JsonDocument Open(string path) {
        using var file = File.OpenRead(path);
        if (!path.EndsWith(".gz")) return JsonDocument.Parse(file);
        using var unpacked = new GZipStream(file, CompressionMode.Decompress);
        return JsonDocument.Parse(unpacked);
    }

    static IEnumerable<JsonElement> All(JsonElement e, string name) =>
        e.TryGetProperty(name, out var list) && list.ValueKind == JsonValueKind.Array
            ? list.EnumerateArray() : Enumerable.Empty<JsonElement>();

    static string Text(JsonElement e, string name) =>
        e.TryGetProperty(name, out var value) && value.ValueKind == JsonValueKind.String
            ? value.GetString() : "";

    static bool Is(JsonElement e, string name) =>
        e.TryGetProperty(name, out var value) && value.ValueKind == JsonValueKind.True;

    public void ReadExploited(string path) {
        using var json = Open(path);
        foreach (var one in All(json.RootElement, "vulnerabilities")) {
            exploited.Add(Text(one, "cveID"));
        }
        exploited.Remove("");
    }

    /// Returns how many weaknesses the list has.
    public int Read(string path) {
        using var json = Open(path);
        var count = 0;
        foreach (var one in All(json.RootElement, "vulnerabilities")) {
            Add(one.GetProperty("cve"));
            count++;
        }
        return count;
    }

    void Add(JsonElement cve) {
        var number = Text(cve, "id");
        if (Text(cve, "vulnStatus") == "Rejected") return;
        var ranges = new List<(string, string)>();
        foreach (var configuration in All(cve, "configurations")) {
            var nodes = All(configuration, "nodes").ToList();
            var both = Text(configuration, "operator") == "AND";
            for (var i = 0; i < nodes.Count; i++) {
                if (Is(nodes[i], "negate")) continue;
                // "PHP, but only on Windows" cannot be seen from outside. On hardware it can.
                var needs = both && nodes.Where((_, j) => j != i)
                    .Any(n => All(n, "cpeMatch").Any(c => !Text(c, "criteria").Contains(":2.3:h:")));
                if (needs || Text(nodes[i], "operator") == "AND") continue;
                foreach (var match in All(nodes[i], "cpeMatch")) {
                    if (!Is(match, "vulnerable")) continue;
                    var product = Product(Text(match, "criteria"), out var version);
                    var range = product == null ? null : Range(match, version);
                    if (range != null) ranges.Add((product, range));
                }
            }
        }
        foreach (var e in extra[number]) ranges.Add((e[0], e[1]));
        if (ranges.Count == 0) return;
        var attacks = exploited.Contains(number) || Text(cve, "cisaExploitAdd") != "";
        if (!Judge(cve, attacks, out var meaning)) return;
        done.Add(number);
        foreach (var (product, range) in ranges) {
            if (!products.TryGetValue(product, out var lines)) {
                products[product] = lines = new(StringComparer.Ordinal);
            }
            lines.Add($"{product}|{range}|{number}|{meaning}");
        }
    }

    static string Key(string name) =>
        new(name.Where(char.IsAsciiLetterOrDigit).Select(char.ToLowerInvariant).ToArray());

    /// The name in the app for cpe:2.3:part:maker:product:version:update:..., or null.
    string Product(string criteria, out string version) {
        var parts = Regex.Split(criteria, @"(?<!\\):").Select(p => p.Replace("\\", "")).ToArray();
        version = "";
        if (parts.Length < 7 || parts[2] == "h") return null;
        version = parts[5];
        if (version != "*" && version != "-" && parts[6] != "*" && parts[6] != "-") {
            version += parts[6];
        }
        if (programs.TryGetValue(parts[3] + ":" + parts[4], out var known)) return known;
        return parts[4].EndsWith("_firmware") && makers.Contains(parts[3]) ? Key(parts[4]) : null;
    }

    static string Plain(string version) => Regex.Replace(version, @"[^0-9A-Za-z._+~-]", "_");

    /// Null when the list does not say which versions.
    static string Range(JsonElement match, string version) {
        if (version == "-") return null;
        if (version != "*") return "=" + Plain(version);
        var limits = new[] {
            (">=", "versionStartIncluding"), (">", "versionStartExcluding"),
            ("<", "versionEndExcluding"), ("<=", "versionEndIncluding"),
        };
        var all = limits.Select(l => (l.Item1, Text(match, l.Item2))).Where(l => l.Item2 != "");
        var range = string.Join(",", all.Select(l => l.Item1 + Plain(l.Item2)));
        return range == "" ? "*" : range;
    }

    /// The columns behind the number. False when it cannot be used over the network, or when
    /// nobody has rated it yet and there are no attacks either.
    static bool Judge(JsonElement cve, bool attacks, out string meaning) {
        double points = 0;
        var vector = "";
        if (cve.TryGetProperty("metrics", out var metrics)) {
            var names = new[] {
                "cvssMetricV31", "cvssMetricV30", "cvssMetricV40", "cvssMetricV2",
            };
            // The rating of NIST counts more than that of the maker.
            var rated = names.SelectMany(n =>
                All(metrics, n).OrderBy(m => Text(m, "type") == "Primary" ? 0 : 1));
            foreach (var rating in rated.Take(1)) {
                var data = rating.GetProperty("cvssData");
                points = data.GetProperty("baseScore").GetDouble();
                vector = "/" + Text(data, "vectorString") + "/";
            }
        }
        meaning = "";
        bool Has(params string[] parts) => parts.Any(p => vector.Contains("/" + p + "/"));
        if (!attacks && (points == 0 || Has("AV:L", "AV:P"))) return false;

        var about = All(cve, "descriptions").Where(d => Text(d, "lang") == "en")
            .Select(d => Text(d, "value")).FirstOrDefault() ?? "";
        about = Regex.Replace(about, @"[\s|\p{C}]+", " ").Trim();
        var kinds = All(cve, "weaknesses").SelectMany(w => All(w, "description"))
            .Select(d => Text(d, "value")).ToHashSet();
        bool Kind(params int[] all) => all.Any(n => kinds.Contains("CWE-" + n));
        bool Says(string pattern) => Regex.IsMatch(about, pattern, RegexOptions.IgnoreCase);

        var reads = Has("C:H", "C:L", "C:C", "C:P", "VC:H", "VC:L");
        var changes = Has("I:H", "I:L", "I:C", "I:P", "VI:H", "VI:L");
        var stops = Has("A:H", "A:L", "A:C", "A:P", "VA:H", "VA:L");
        var runs = Kind(77, 78, 94)
            || Says(@"(execut\w*|run) (of )?(arbitrary|remote|malicious|unauthori[sz]ed)"
                + @"|(code|command) (execution|injection)");
        var enters = Kind(287, 288, 290, 294, 306, 798, 1392)
            || Says(@"authentication bypass|bypass\w* (the )?authentication"
                + @"|(gain|escalat)\w* (administrat\w+ |root |elevated )?(privilege|access)");
        var effect = runs && (changes || vector == "") ? "run"
            : enters && (reads || changes || vector == "") ? "enter"
            : reads && !changes ? "read"
            : changes ? "change"
            : stops ? "stop" : "other";
        var how = new List<string>();
        if (Has("PR:N", "Au:N")) how.Add("open");
        if (Has("AC:H", "AT:P", "UI:R", "UI:A", "UI:P")) how.Add("hard");
        var tenth = (int)Math.Round(points * 10);
        var word = string.Join(" ", how);
        meaning = $"{tenth}|{(attacks ? "x" : "-")}|{effect}|{word}|{Short(about)}";
        return true;
    }

    /// The first sentence, or what fits of it.
    static string Short(string text) {
        const int most = 160;
        var end = Regex.Match(text, @"[^.\s]{2,}\.(?=\s+[A-Z])");
        if (end.Success) text = text[..(end.Index + end.Length - 1)];
        if (text.Length <= most) return text.TrimEnd('.');
        var space = text.LastIndexOf(' ', most - 1);
        return text[..(space > 0 ? space : most - 1)] + "…";
    }

    public string Result(string day) {
        var text = new StringBuilder("data\n" + day + "\n");
        foreach (var lines in products.Values) {
            foreach (var line in lines) text.Append(line).Append('\n');
        }
        return text.ToString();
    }

    public static byte[] Pack(string text) {
        var packed = new MemoryStream();
        using (var zlib = new ZLibStream(packed, CompressionLevel.SmallestSize)) {
            zlib.Write(Encoding.UTF8.GetBytes(text));
        }
        return packed.ToArray();
    }
}
'@

$first = 2002
$today = [DateTime]::UtcNow
$list = 'known_exploited_vulnerabilities.json'
$temp = $null
if (-not $From) {
    $From = $Keep
    if (-not $From) {
        $temp = $From = Join-Path ([IO.Path]::GetTempPath()) "bsip-flaws-$PID"
    }
    New-Item -ItemType Directory -Force $From | Out-Null
    $places = @{ $list = "https://raw.githubusercontent.com/cisagov/kev-data/develop/$list" }
}
try {
    if ($places) {
        foreach ($year in $first..$today.Year) {
            $name = "nvdcve-2.0-$year.json.gz"
            $places[$name] = "https://nvd.nist.gov/feeds/json/cve/2.0/$name"
        }
        foreach ($name in $places.Keys | Sort-Object) {
            "Fetching $name"
            Invoke-WebRequest $places[$name] -OutFile (Join-Path $From $name)
        }
    }
    $flaws = [Flaws]::new($programs, $makers, $extra)
    $flaws.ReadExploited((Resolve-Path (Join-Path $From $list)).Path)
    if ($flaws.Exploited -eq 0) { throw "Nothing in $list." }
    # A year that is missing would look like safety, so it is an error. In January the newest
    # list may not be there yet; only that one may be missing.
    foreach ($year in $first..$today.Year) {
        $path = "nvdcve-2.0-$year.json.gz", "nvdcve-2.0-$year.json" |
            ForEach-Object { Join-Path $From $_ } | Where-Object { Test-Path $_ } |
            Select-Object -First 1
        if (-not $path) {
            if ($year -eq $today.Year -and $today.Month -eq 1) { continue }
            throw "The list of $year is missing in $From."
        }
        $count = $flaws.Read((Resolve-Path $path).Path)
        if ($count -eq 0) { throw "Nothing in $path." }
        "${year}: $count weaknesses"
    }
} finally {
    if ($temp -and (Test-Path $temp)) { Remove-Item -Recurse -Force $temp }
}
foreach ($number in $flaws.Missing) { Write-Warning "$number is not in the lists." }
if ($flaws.Lines -eq 0) { throw 'No weakness of a known product.' }

$day = $today.ToString('yyyy-MM-dd', [cultureinfo]::InvariantCulture)
$packed = [Flaws]::Pack($flaws.Result($day))
$digest = [Convert]::ToHexString([Security.Cryptography.SHA256]::HashData($packed)).ToLower()
$about = "data`n$day`n$($packed.Length)`n$digest`n"
New-Item -ItemType Directory -Force $Out | Out-Null
$Out = (Resolve-Path $Out).Path
Remove-Item "$Out\BSIPFlaws.dat", "$Out\BSIPFlaws.txt" -ErrorAction Ignore
"$($flaws.Lines) lines for $($flaws.Products) products, $($packed.Length) bytes."
. $PSScriptRoot\signing.ps1
$signature = Get-Signature $about
if (-not $signature) { return }
$head = [Text.Encoding]::ASCII.GetBytes("$about$signature`n")
[IO.File]::WriteAllBytes("$Out\BSIPFlaws.txt", $head)
[IO.File]::WriteAllBytes("$Out\BSIPFlaws.dat", $head + $packed)
"Signed. Both files in $Out belong to the release with the tag `"data`" on GitHub, which must be"
'marked as a pre-release, so that it never passes as the newest version of the app.'
