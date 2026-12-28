#Requires -Version 7.3
# Run from a trusted checkout on the maintainer's Windows signing machine.
[CmdletBinding(DefaultParameterSetName='Publish')]
param(
    [Parameter(Mandatory, ParameterSetName='Publish')]
    [ValidatePattern('^v[0-9]+\.[0-9]+\.[0-9]+$')][string]$Tag,
    [Parameter(Mandatory, ParameterSetName='Publish')]
    [ValidatePattern('^[0-9a-fA-F]{64}$')][string]$ExpectedSha256,
    [Parameter(Mandatory, ParameterSetName='Test')][switch]$SelfTest
)
$ErrorActionPreference = 'Stop'
$repo = 'hasnainmumtaz/windows-island'
function Invoke-ReleaseGh {
    $result = & gh @args
    if ($LASTEXITCODE -ne 0) { throw 'GitHub operation failed. Check the draft before retrying.' }
    return $result
}
function Get-ReleaseSignature([byte[]]$Message) {
    $key = [Security.Cryptography.CngKey]::Open('WindowsIsland.Release.P256.v1')
    $signer = [Security.Cryptography.ECDsaCng]::new($key)
    try {
        $pin = [IO.File]::ReadAllBytes((Join-Path $PSScriptRoot '../src/update/publisher.der'))
        if ([Convert]::ToBase64String($pin) -cne [Convert]::ToBase64String($signer.ExportSubjectPublicKeyInfo())) {
            throw 'This Windows profile does not match the pinned publisher.'
        }
        $alg = [Security.Cryptography.HashAlgorithmName]::SHA256
        $sig = $signer.SignData($Message, $alg)
        if ($sig.Length -ne 64 -or !$signer.VerifyData($Message, $sig, $alg)) {
            throw 'Release signature self-check failed.'
        }
        return ,$sig
    } finally { $signer.Dispose(); $key.Dispose() }
}
if ($SelfTest) {
    $null = Get-ReleaseSignature ([Text.Encoding]::ASCII.GetBytes('Windows Island offline signature self-test v1'))
    Write-Host 'Local signing key matches the updater.'
    return
}

$env:GH_HOST = 'github.com'
$root = Split-Path -Parent $PSScriptRoot
$sha = git -C $root rev-parse HEAD
if ($LASTEXITCODE -or (git -C $root status --porcelain --untracked-files=no)) {
    throw 'Use a clean checkout of the release commit.'
}
& "$PSScriptRoot/check-release.ps1" -Tag $Tag -Commit $sha
$release = Invoke-ReleaseGh release view $Tag --repo $repo --json 'isDraft,isPrerelease,assets,tagName' | ConvertFrom-Json
if (!$release.isDraft -or $release.isPrerelease -or $release.tagName -cne $Tag) {
    throw 'Expected the exact stable release draft.'
}
$name = "Windows-Island-$Tag-windows-x64.zip"
$files = @($release.assets.name)
if ($files.Count -ne 2 -or $files -cnotcontains $name -or $files -cnotcontains "$name.sha256") {
    throw 'Expected only the portable ZIP and its SHA-256 file in the draft.'
}
$dir = [IO.Directory]::CreateTempSubdirectory('IslandSign-')
try {
    Invoke-ReleaseGh release download $Tag --repo $repo --dir $dir.FullName --pattern $name --pattern "$name.sha256"
    $zip = Join-Path $dir.FullName $name
    $digest = (Get-FileHash -LiteralPath $zip -Algorithm SHA256).Hash.ToLowerInvariant()
    $line = "$digest  $name`n"
    if ($digest -ne $ExpectedSha256 -or [IO.File]::ReadAllText("$zip.sha256") -cne $line) {
        throw 'The draft does not match the independently checked build digest.'
    }
    $signature = Get-ReleaseSignature ([Text.Encoding]::ASCII.GetBytes($line))
    [IO.File]::WriteAllBytes("$zip.sig", $signature)
    Invoke-ReleaseGh release upload $Tag "$zip.sig" --repo $repo
    & "$PSScriptRoot/check-release.ps1" -Tag $Tag -Commit $sha
    $draftApi = Invoke-ReleaseGh release view $Tag --repo $repo --json apiUrl --jq .apiUrl
    if (!($draftApi -cmatch '^https://api\.github\.com/repos/hasnainmumtaz/windows-island/releases/([0-9]+)$')) {
        throw 'Invalid draft identifier.'
    }
    $final = Invoke-ReleaseGh api "repos/$repo/releases/$($Matches[1])" | ConvertFrom-Json
    if (!$final.draft -or $final.prerelease -or $final.tag_name -cne $Tag -or $final.assets.Count -ne 3) { throw 'The draft changed.' }
    foreach ($file in @($name, "$name.sha256", "$name.sig")) {
        $asset = @($final.assets | Where-Object name -CEQ $file)
        $hash = (Get-FileHash -LiteralPath (Join-Path $dir.FullName $file) -Algorithm SHA256).Hash
        if ($asset.Count -ne 1 -or $asset[0].digest -ne "sha256:$hash") { throw "Asset changed: $file" }
    }
    Invoke-ReleaseGh release edit $Tag --repo $repo --draft=false --latest
} finally {
    foreach ($file in @($name, "$name.sha256", "$name.sig")) {
        [IO.File]::Delete((Join-Path $dir.FullName $file))
    }
    $dir.Delete()
}
