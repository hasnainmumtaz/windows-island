#Requires -Version 7.3
# No network access. Exercise the release policy with simulated GitHub responses.
$ErrorActionPreference = 'Stop'
$repo = 'hasnainmumtaz/windows-island'
$commit = 'a' * 40
$prior = 'b' * 40
$tree = 'c' * 40
function gh {
    $global:LASTEXITCODE = 0
    $path = $args[-1]
    $data = switch -Wildcard ($path) {
        '*/commits/main' {
            @{sha=$commit; commit=@{tree=@{sha=$tree}}}
        }
        '*/commits/stable' {
            $ref = if ($case -eq 'different stable code') { $prior } else { $tree }
            @{sha=$prior; commit=@{tree=@{sha=$ref}}}
        }
        '*/commits/v1.2.3' {
            $ref = if ($case -eq 'wrong tag') { $prior } else { $commit }
            @{sha=$ref}
        }
        '*/pulls' {
            $head = $path.Split('/')[-2]
            $base = if ($head -ceq $commit) { 'main' } else { 'stable' }
            if ($case -eq "missing $base PR") { return '[]' }
            @{merged_at='2026-01-01';merge_commit_sha=$head;base=@{ref=$base;repo=@{full_name=$repo}}}
        }
        '*/actions/workflows/windows.yml/runs*' {
            if ($case -eq 'API error') { $global:LASTEXITCODE=1; return '{}' }
            $state = if ($case -eq 'failed CI') { 'failure' } else { 'success' }
            $ref = if ($case -eq 'old CI') { $prior } else { $commit }
            @{workflow_runs=@(@{id=1;head_sha=$ref;conclusion=$state})}
        }
        default { throw "Unexpected request $path" }
    }
    ConvertTo-Json $data -Depth 8
}
foreach ($case in 'valid','wrong tag','different stable code','missing main PR','missing stable PR','failed CI','old CI','API error') {
    $passed = $false
    try {
        & "$PSScriptRoot/../scripts/check-release.ps1" -Tag v1.2.3 -Commit $commit
        $passed = $true
    } catch {
        if ($case -eq 'valid') { throw }
    }
    if ($passed -ne ($case -eq 'valid')) { throw "Wrong decision for $case" }
    Write-Host "Passed $case"
}
$global:LASTEXITCODE = 0
