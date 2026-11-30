# Disposable runtime QA only. Never manufacture a journal, token age, or archive origin.
function Advanced-WaitReady([string]$Label) {
    $deadline = [DateTime]::UtcNow.AddSeconds(30)
    do {
        $tree = Get-Tree $Label
        try { Unique-Button $tree '从备份恢复' | Out-Null; return $tree } catch { Start-Sleep -Milliseconds 500 }
    } until ([DateTime]::UtcNow -gt $deadline)
    throw 'Owned installed application did not return to ready data management'
}

function Advanced-Expiry([string]$Archive) {
    $before = Core-Python 'fingerprint' $script:qaDataDir 'expiry-before-fingerprint'
    $beforeResidue = Core-Residue 'expiry-before-residue'
    Core-PrepareRestore $Archive 'expiry-prepare' | Out-Null
    $pending = Core-Residue 'expiry-pending-residue'
    if ($pending['.restore-staging'] -ne 1) { throw 'Expiry requires one actual prepared staging directory' }
    $clock = [Diagnostics.Stopwatch]::StartNew()
    $nextCheckpoint = 0
    while ($clock.Elapsed.TotalSeconds -lt 905) {
        if ($clock.Elapsed.TotalSeconds -ge $nextCheckpoint) {
            Save-Json 'expiry-elapsed-checkpoint' @{ elapsedSeconds = $clock.Elapsed.TotalSeconds; utc = [DateTime]::UtcNow.ToString('o'); method = 'real monotonic elapsed time; no clock changes' }
            $nextCheckpoint += 30
        }
        Start-Sleep -Seconds 1
    }
    Save-Json 'expiry-elapsed-final' @{ elapsedSeconds = $clock.Elapsed.TotalSeconds; utc = [DateTime]::UtcNow.ToString('o') }
    Core-InvokeButton '替换为此备份' 'expiry-confirm-after-real-wait'
    $tree = Core-WaitText '恢复未完成' 'expiry-rejection-tree'
    if ((Core-Text $tree) -notmatch '过期|失效') { throw 'Real elapsed token did not produce expiry/invalid-token refusal' }
    Advanced-WaitReady 'expiry-ready-tree' | Out-Null
    Capture 'expiry-rejected-after-real-fifteen-minutes' $script:qaMainHwnd
    Core-JsonEqual $before (Core-Python 'fingerprint' $script:qaDataDir 'expiry-after-fingerprint') 'Expired confirmation leaves all data unchanged'
    $afterResidue = Core-Residue 'expiry-after-residue'
    Core-AssertClean $afterResidue
    Core-JsonEqual $beforeResidue.safety $afterResidue.safety 'Expired confirmation does not create/prune safety backups'
}

function Invoke-ExpiryScenes([string]$DataDir, [string]$Exe, [long]$MainHwnd) {
    $script:qaDataDir = $DataDir; $script:qaExe = $Exe; $script:qaMainHwnd = $MainHwnd
    $script:taskRoot = Join-Path $env:RUNNER_TEMP "tradequill-84-$env:GITHUB_RUN_ID"
    New-Item -ItemType Directory -Path $script:taskRoot -Force | Out-Null
    @{ profile = 'fresh-disposable-hosted-Windows-profile'; run = $env:GITHUB_RUN_ID } | ConvertTo-Json | Set-Content (Join-Path $script:taskRoot 'owned-profile.json')
    $env:TQ84_DATA_DIR = $DataDir; $env:TQ84_TASK_ROOT = $script:taskRoot; $env:TQ84_APP_STOPPED = 'false'
    $script:coreLedger = [ordered]@{ phase = 'expiry'; candidateSha = $ledger.candidateSha; packageRun = $ledger.packageRun; harnessRun = $env:GITHUB_RUN_ID; scenes = @(); focusObservations = @(); noFabricatedState = $true }
    if ([string]$config.mac_archive -notmatch '^[A-Za-z0-9._-]+\.tqbackup$' -or [string]$config.mac_archive_sha256 -notmatch '^[0-9a-f]{64}$') { throw 'Advanced bootstrap requires genuine synthetic archive provenance' }
    $archive = Join-Path (Join-Path $PSScriptRoot 'input') ([string]$config.mac_archive)
    $source = Core-Python 'archive' $archive 'advanced-bootstrap-source'
    if ($source.sha256 -ne $config.mac_archive_sha256 -or $source.manifest.sourcePlatform -ne 'macos') { throw 'Advanced bootstrap source hash/origin mismatch' }
    Core-Scene 'advanced-genuine-archive-bootstrap' {
        Core-Restore $archive 'advanced-bootstrap' $source.manifest.schemaVersion | Out-Null
        Core-JsonEqual $source.fingerprint (Core-Python 'fingerprint' $script:qaDataDir 'advanced-bootstrap-fingerprint') 'Advanced synthetic bootstrap equals genuine source'
    } -Critical
    Core-Scene 'real-fifteen-minute-token-expiry' { Advanced-Expiry $archive }
    Save-Json 'expiry-ledger' $script:coreLedger
    $failed = @($script:coreLedger.scenes | Where-Object { $_.result -ne 'OBSERVED_PENDING_SCREENSHOT_REVIEW' })
    if ($failed.Count) { throw "$($failed.Count) expiry scenes remain failed/unverified" }
}
