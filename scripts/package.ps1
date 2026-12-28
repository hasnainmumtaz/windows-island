# Run after cargo build --locked --workspace --release.
[CmdletBinding()]
param([string]$Tag)

$ErrorActionPreference = 'Stop'
$product = 'Windows Island'
$root = Split-Path -Parent $PSScriptRoot
$manifest = Join-Path $root 'Cargo.toml'
$metadata = cargo metadata --locked --no-deps --format-version 1 --manifest-path $manifest
if ($LASTEXITCODE -ne 0) { throw 'Could not read Cargo workspace metadata.' }
$workspace = $metadata | ConvertFrom-Json
$app = $workspace.packages | Where-Object { $_.manifest_path -eq $manifest }
$version = $app.version
if ($version -notmatch '^[0-9]+\.[0-9]+\.[0-9]+$') { throw 'Expected the root package version to be X.Y.Z.' }
if ($Tag -and $Tag -cne "v$version") { throw "Tag $Tag does not match v$version in Cargo.toml." }

$release = Join-Path $workspace.target_directory 'release'
$binary = Get-Item -LiteralPath (Join-Path $release "$($app.name).exe")
$cli = Get-Item -LiteralPath (Join-Path $release 'island-dev.exe')
if ($binary.VersionInfo.FileVersion -ne $version) {
    throw "Expected executable version $version. Check island.rc, the Windows SDK and the release build."
}

$dist = Join-Path $root 'target\dist'
$stage = Join-Path $dist 'portable'
New-Item -ItemType Directory -Force -Path $stage | Out-Null
$launcher = Join-Path $stage "$product.exe"
Copy-Item -LiteralPath $binary.FullName -Destination $launcher -Force

# Only ship the two explicit binaries. Exclude user preferences and unrelated builds.
$name = "$($product.Replace(' ', '-'))-v$version-windows-x64.zip"
$zip = Join-Path $dist $name
Compress-Archive -LiteralPath $launcher, $cli.FullName -DestinationPath $zip -Force
$hash = (Get-FileHash -Algorithm SHA256 -LiteralPath $zip).Hash.ToLowerInvariant()
Set-Content -LiteralPath "$zip.sha256" -Value "$hash  $name`n" -NoNewline -Encoding ascii
Write-Output $zip, "$zip.sha256"
