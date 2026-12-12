#Requires -Version 7.0
<#
.SYNOPSIS
Writes the licenses of every crate built into soundpeats-pc.exe to one text file.

.DESCRIPTION
Follows the normal (not build or dev) dependencies of the package for the host target, using
`cargo metadata`, and copies each crate's LICENSE / COPYING / NOTICE files. Identical texts are
written once. The installer ships the result as THIRD_PARTY_LICENSES.txt.
#>
param(
    [Parameter(Mandatory)] [string] $Output,
    [switch] $Offline
)
$ErrorActionPreference = 'Stop'

$root = Split-Path $PSScriptRoot -Parent
$target = (rustc -vV | Select-String '^host: (.+)$').Matches[0].Groups[1].Value
$cargoArgs = @('metadata', '--format-version', '1', '--filter-platform', $target, '--manifest-path', (Join-Path $root 'Cargo.toml'))
if ($Offline) { $cargoArgs += '--offline' }
$meta = cargo @cargoArgs | ConvertFrom-Json -Depth 100
if ($LASTEXITCODE) { throw 'cargo metadata failed' }

$packages = @{}
foreach ($p in $meta.packages) { $packages[$p.id] = $p }
$nodes = @{}
foreach ($n in $meta.resolve.nodes) { $nodes[$n.id] = $n }

# Walk the normal dependencies from the root package.
$rootId = $meta.resolve.root
$seen = [System.Collections.Generic.HashSet[string]]::new()
$queue = [System.Collections.Generic.Queue[string]]::new()
$queue.Enqueue($rootId)
while ($queue.Count) {
    $id = $queue.Dequeue()
    if (-not $seen.Add($id)) { continue }
    foreach ($dep in $nodes[$id].deps) {
        if ($dep.dep_kinds | Where-Object { $null -eq $_.kind }) { $queue.Enqueue($dep.pkg) }
    }
}
$seen.Remove($rootId) | Out-Null

$crates = $seen | ForEach-Object { $packages[$_] } | Sort-Object name, version
$texts = [ordered]@{}   # text -> number
$entries = foreach ($c in $crates) {
    $dir = Split-Path $c.manifest_path -Parent
    $files = Get-ChildItem -LiteralPath $dir -File |
        Where-Object { $_.Name -match '^(LICEN[CS]E|COPYING|NOTICE|UNLICENSE)' } | Sort-Object Name
    $refs = @(foreach ($f in $files) {
        $text = (Get-Content -LiteralPath $f.FullName -Raw).Trim() -replace "`r`n", "`n"
        if (-not $texts.Contains($text)) { $texts[$text] = $texts.Count + 1 }
        "[$($texts[$text])]"
    })
    [pscustomobject]@{ Crate = $c; Refs = $refs }
}

# Some crates keep their license files outside the published package (e.g. at the root of
# their workspace). Apache-2.0 asks only for a copy of the license itself, which is already
# collected from other crates; BSL-1.0 asks for nothing in binary form.
$apache = $texts.GetEnumerator() | Where-Object { $_.Key -match '^\s*Apache License\s+Version 2\.0, January 2004' } |
    Select-Object -First 1
$lines = [System.Collections.Generic.List[string]]::new()
$missing = @()
foreach ($e in $entries) {
    $c = $e.Crate
    $license = if ($c.license) { $c.license } else { 'see repository' }
    $text = if ($e.Refs) {
        $e.Refs -join ' '
    } elseif ($apache -and $license -match '\bApache-2\.0\b') {
        "[$($apache.Value)] (used under Apache-2.0; the crate ships no license file)"
    } elseif ($license -match '\bBSL-1\.0\b') {
        '(Boost Software License 1.0: no notice is required in binary form)'
    } else {
        $missing += "$($c.name) $($c.version)"
        '(none shipped with the crate; see its license above)'
    }
    $where = if ($c.repository) { "  $($c.repository)" } else { '' }
    $lines.Add("$($c.name) $($c.version) - $license$where")
    $lines.Add("    license text: $text")
}

$out = [System.Text.StringBuilder]::new()
[void]$out.AppendLine("$($packages[$rootId].metadata.'display-name') includes the following third-party software.")
[void]$out.AppendLine('Each entry gives the crate, its license and the license texts that came with it.')
[void]$out.AppendLine()
foreach ($l in $lines) { [void]$out.AppendLine($l) }
foreach ($t in $texts.GetEnumerator()) {
    [void]$out.AppendLine()
    [void]$out.AppendLine(('=' * 78))
    [void]$out.AppendLine("[$($t.Value)]")
    [void]$out.AppendLine(('=' * 78))
    [void]$out.AppendLine($t.Key)
}
New-Item -ItemType Directory -Force (Split-Path $Output -Parent) | Out-Null
[System.IO.File]::WriteAllText($Output, ($out.ToString() -replace "`r?`n", "`r`n"), [System.Text.UTF8Encoding]::new($false))
Write-Host "$($crates.Count) crates, $($texts.Count) distinct license texts -> $Output"
if ($missing) { Write-Warning "No license file in: $($missing -join ', ')" }
