#Requires -Version 7.2
[CmdletBinding()]
param(
    [Parameter(Mandatory)][ValidatePattern('^v[0-9]+\.[0-9]+\.[0-9]+$')][string]$Tag,
    [Parameter(Mandatory)][ValidatePattern('^[0-9a-f]{40}$')][string]$Commit
)
$ErrorActionPreference = 'Stop'
$repo = 'hasnainmumtaz/windows-island'
function Read-RepositoryApi([string]$Path) {
    $json = gh api --hostname github.com "repos/$repo/$Path"
    if ($LASTEXITCODE -ne 0) { throw "Could not verify $Path" }
    return $json | ConvertFrom-Json
}
$main = Read-RepositoryApi 'commits/main'
$stable = Read-RepositoryApi 'commits/stable'
$tagged = Read-RepositoryApi "commits/$Tag"
if ($main.sha -cne $Commit -or $tagged.sha -cne $Commit) {
    throw 'Tag, main and candidate commit must match.'
}
if (!$main.commit.tree.sha -or $main.commit.tree.sha -cne $stable.commit.tree.sha) {
    throw 'The stable and main source trees differ.'
}
foreach ($ref in @(@{branch='stable'; sha=$stable.sha}, @{branch='main'; sha=$main.sha})) {
    $pulls = Read-RepositoryApi "commits/$($ref.sha)/pulls"
    $merged = @($pulls | Where-Object {
        $_.base.repo.full_name -ceq $repo -and $_.base.ref -ceq $ref.branch -and
        $_.merged_at -and $_.merge_commit_sha -ceq $ref.sha
    })
    if (!$merged.Count) { throw "Missing merged pull request for $($ref.branch)." }
}
$runs = Read-RepositoryApi "actions/workflows/windows.yml/runs?branch=main&event=push&head_sha=$Commit&per_page=1"
$latest = $runs.workflow_runs | Select-Object -First 1
if ($latest.head_sha -cne $Commit -or $latest.conclusion -cne 'success') {
    throw 'The latest Windows CI run on this exact main commit must pass first.'
}
Write-Host "Checked $Tag at $Commit, matching stable tree, merged PRs and CI run $($latest.id)."
