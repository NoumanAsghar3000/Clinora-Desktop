# Writes the list of everything an installation put in its folder: "<relative path>|<size>|<sha256>", one line per file, sorted.
# CI runs it after BOTH installers (slim and WebView2-bundled) were installed with the same choices, and tools/compare_manifests.py proves the two
# lists hold the same files (and byte-identical engines) - so the slim installer has every feature the bundled one has.
# The uninstaller (unins000.*) is the only thing that legitimately differs between the two setup programs, and install.json is written per install.
# usage: ./tools/installed_manifest.ps1 -AppDir <install folder> -Out <manifest file>
param([Parameter(Mandatory)][string]$AppDir, [Parameter(Mandatory)][string]$Out)
$ErrorActionPreference = 'Stop'
if (-not (Test-Path -LiteralPath $AppDir)) { throw "install folder not found: $AppDir" }
$root = (Resolve-Path -LiteralPath $AppDir).Path.TrimEnd('\')
$lines = Get-ChildItem -LiteralPath $root -Recurse -File -Force |
  Where-Object { $_.Name -notlike 'unins000.*' -and $_.Name -ne 'install.json' } |
  ForEach-Object {
    $rel = $_.FullName.Substring($root.Length + 1).Replace('\', '/')
    '{0}|{1}|{2}' -f $rel, $_.Length, (Get-FileHash -LiteralPath $_.FullName -Algorithm SHA256).Hash.ToLowerInvariant()
  } | Sort-Object
if (-not $lines) { throw "no files found under $root" }
New-Item -ItemType Directory -Force (Split-Path -Parent $Out) | Out-Null
[IO.File]::WriteAllLines($Out, [string[]]$lines, (New-Object System.Text.UTF8Encoding($false)))
"manifest: $(@($lines).Count) files -> $Out"
