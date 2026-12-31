# Measures GOAT Suite (goat.exe) memory and CPU; appends to docs/engineering/footprint-suite.md.
# Prerequisites: build and start goat, wait until idle (or load scenario you label).
#
#   powershell -NoProfile -File scripts/measure-suite.ps1 -Seconds 60 -Label "suite idle bar default"
#
param(
    [int]$Seconds = 60,
    [Parameter(Mandatory = $true)][string]$Label,
    [string]$ProcessName = 'goat',
    [string]$ExePath = ''
)
$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot -Parent
$out = Join-Path $root 'docs\engineering\footprint-suite.md'

if ($ExePath -ne '') {
    if (-not (Test-Path $ExePath)) { throw "Exe not found: $ExePath" }
    $fi = Get-Item $ExePath
    $sizeMb = [math]::Round($fi.Length / 1MB, 2)
} else {
    $sizeMb = ''
}

$p = Get-Process $ProcessName -ErrorAction SilentlyContinue | Select-Object -First 1
if (-not $p) { throw "$ProcessName is not running — start goat.exe first" }

$cpus = [Environment]::ProcessorCount
$cpuStart = $p.TotalProcessorTime
$wallStart = Get-Date
$counters = @("\Process($ProcessName)\Working Set - Private", "\Process($ProcessName)\Private Bytes")
$samples = Get-Counter -Counter $counters -SampleInterval 1 -MaxSamples $Seconds
$p.Refresh()
$elapsed = ((Get-Date) - $wallStart).TotalSeconds
$cpuPct = ($p.TotalProcessorTime - $cpuStart).TotalSeconds / ($elapsed * $cpus) * 100

$values = { param($name) $samples.CounterSamples | Where-Object { $_.Path -like "*$name" } | ForEach-Object CookedValue }
$mb = { param($b) [math]::Round($b / 1MB, 1) }
$tm = & $values 'working set - private'
$pb = & $values 'private bytes'
$avgTm = & $mb (($tm | Measure-Object -Average).Average)
$maxTm = & $mb (($tm | Measure-Object -Maximum).Maximum)
$avgPb = & $mb (($pb | Measure-Object -Average).Average)
$cpuText = [math]::Round($cpuPct, 3)

if (-not (Test-Path $out)) {
    @(
        '# GOAT Suite footprint',
        '',
        'TM memory = private working set (Task Manager). Private bytes includes graphics driver commit. CPU = avg % of all logical CPUs.',
        '',
        '| Label | Date | Seconds | Exe MB (optional) | Avg TM MB | Max TM MB | Avg private MB | Avg CPU % |',
        '|---|---|---|---|---|---|---|---|'
    ) | Set-Content -Path $out -Encoding utf8
}
$row = "| $Label | $(Get-Date -Format 'yyyy-MM-dd HH:mm') | $Seconds | $sizeMb | $avgTm | $maxTm | $avgPb | $cpuText |"
Add-Content -Path $out -Value $row -Encoding utf8
Write-Host $row