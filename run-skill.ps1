#!/usr/bin/env pwsh
# Headless runner for script skills:
#   powershell -NoProfile -File run-skill.ps1 --run-skill <name> [key=value ...]
# Exits 0 when no skill was requested.
$ErrorActionPreference = "Stop"

if (-not $args -or $args[0] -ne "--run-skill") { exit 0 }

$name = $args[1]
$params = @{}
foreach ($pair in ($args | Select-Object -Skip 2)) {
  $idx = $pair.IndexOf("=")
  if ($idx -gt 0) { $params[$pair.Substring(0, $idx)] = $pair.Substring($idx + 1) }
}

$dataDir = Join-Path $env:APPDATA "sabaguy"
$skillFile = Join-Path (Join-Path $dataDir "skills") "$name.toml"
if (-not (Test-Path -LiteralPath $skillFile)) {
  Write-Error "skill '$name' not found at $skillFile"
  exit 1
}

$raw = Get-Content -LiteralPath $skillFile -Raw
$command = ""
if ($raw -match '(?m)^command\s*=\s*"(.+?)"') { $command = $Matches[1] }
if (-not $command) { Write-Error "skill '$name' has no command"; exit 1 }

$body = ""
if ($raw -match '(?s)body\s*=\s*"""(.*?)"""') { $body = $Matches[1] }
elseif ($raw -match '(?m)^body\s*=\s*"(.+?)"\s*$') { $body = $Matches[1] }

foreach ($k in $params.Keys) {
  $body = $body.Replace("{{$k}}", $params[$k])
}

$tmp = Join-Path $env:TEMP ("sabaguy-skill-" + [guid]::NewGuid().ToString("N"))
New-Item -ItemType Directory -Path $tmp | Out-Null
$bodyFile = Join-Path $tmp "body.txt"
Set-Content -LiteralPath $bodyFile -Value $body -Encoding UTF8

$shell = if ($command -match '\.ps1$') {
  @("powershell", "-NoProfile", "-File", $command)
} elseif ($command -match '\.(cmd|bat)$') {
  @("cmd", "/c", $command)
} else {
  @($command)
}

try {
  & $shell[0] ($shell | Select-Object -Skip 1) $bodyFile
} finally {
  Remove-Item -LiteralPath $tmp -Recurse -Force -ErrorAction SilentlyContinue
}
