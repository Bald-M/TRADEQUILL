# Targeted actual schema6 acceptance after upstream #91; historical schema5 matrix stays separate.
function Invoke-CompatSixScenes([string]$DataDir, [string]$Exe, [long]$MainHwnd) {
    $script:qaDataDir = $DataDir; $script:qaExe = $Exe; $script:qaMainHwnd = $MainHwnd
    $script:taskRoot = Join-Path $env:RUNNER_TEMP "tradequill-84-$env:GITHUB_RUN_ID"
    New-Item -ItemType Directory -Path $script:taskRoot -Force | Out-Null
    @{ profile = 'fresh-disposable-hosted-Windows-profile'; run = $env:GITHUB_RUN_ID } | ConvertTo-Json | Set-Content (Join-Path $script:taskRoot 'owned-profile.json')
    $env:TQ84_DATA_DIR = $DataDir; $env:TQ84_TASK_ROOT = $script:taskRoot; $env:TQ84_APP_STOPPED = 'false'
    $script:coreLedger = [ordered]@{ phase = 'schema6-compatibility-and-nonempty-roundtrip'; candidateSha = $ledger.candidateSha; packageRun = $ledger.packageRun; harnessRun = $env:GITHUB_RUN_ID; scenes = @(); focusObservations = @(); historicalMatrixNotRerun = $true }
    $inputRoot = Join-Path $PSScriptRoot 'input'
    $legacyPath = Join-Path $inputRoot 'windows-schema5-native.tqbackup'
    $legacyProvenance = Get-Content (Join-Path $inputRoot 'windows-schema5-native.provenance.json') -Raw | ConvertFrom-Json
    $legacy = Core-Python 'archive' $legacyPath 'historical-windows5-gui-source'
    if ($legacy.sha256 -ne $legacyProvenance.sha256 -or $legacy.manifest.schemaVersion -ne 5 -or $legacy.manifest.sourcePlatform -ne 'windows') { throw 'Historical genuine Windows5 source mismatch' }
    $seedPath = Join-Path $inputRoot 'schema6-rust-writer-seed.tqbackup'
    $seedProvenance = Get-Content (Join-Path $inputRoot 'schema6-rust-writer-seed.provenance.json') -Raw | ConvertFrom-Json
    $seed = Core-Python 'archive' $seedPath 'synthetic-rust-writer-schema6-source'
    if ($seed.sha256 -ne $seedProvenance.sha256 -or $seed.manifest.schemaVersion -ne 6 -or $seedProvenance.sourceKind -ne 'synthetic Rust-writer fixture') { throw 'Schema6 synthetic seed provenance mismatch' }
    if (-not $seed.fingerprint.tables.knowledge_answers -or $seed.fingerprint.tables.knowledge_answers.rows -lt 1) { throw 'Schema6 source must include nonempty answer drafts' }
    $script:coreLedger.sourceKind = 'synthetic Rust-writer fixture'
    $script:coreLedger.sourceArchiveSha256 = $seed.sha256
    $script:coreLedger.crossPlatformGuiSchema6Claimed = $false
    $portable = Join-Path $evidence 'portable'
    New-Item -ItemType Directory -Path $portable -Force | Out-Null
    $script:windowsSixArchive = Join-Path $portable 'windows6-generated.tqbackup'
    Core-Scene 'restore-genuine-schema5-archive-and-upgrade6' {
        Core-Restore $legacyPath 'windows5-to6' 5 6 | Out-Null
        $check = Core-Python 'upgrade-six' $script:qaDataDir 'windows5-to6-strict-preservation' @('--archive', $legacyPath)
        if (@($check.failures).Count) { throw 'Original schema5 data changed, or new schema6 table was not legitimately empty' }
        if ((Get-FileHash $legacyPath).Hash.ToLowerInvariant() -ne $legacyProvenance.sha256) { throw 'Historical source archive changed' }
    } -Critical
    Core-Scene 'restore-synthetic-writer6-nonempty-answer-draft' {
        Core-Restore $seedPath 'seed6-to-windows6' 6 6 | Out-Null
        $script:sixBaseline = Core-Python 'fingerprint' $script:qaDataDir 'schema6-baseline-fingerprint'
        Core-JsonEqual $seed.fingerprint $script:sixBaseline 'All schema6 source rows including nonempty answer draft'
    } -Critical
    Core-Scene 'schema6-windows-native-create-and-verify' {
        Core-NativeSelect '创建备份' $script:windowsSixArchive 'create-windows6-backup' -Save
        Core-WaitText '备份已完成' 'create-windows6-result-tree' | Out-Null
        $archive = Core-Python 'archive' $script:windowsSixArchive 'windows6-generated-archive'
        if ($archive.manifest.schemaVersion -ne 6 -or $archive.manifest.sourcePlatform -ne 'windows' -or $archive.fingerprint.tables.knowledge_answers.rows -lt 1) { throw 'Windows6 GUI archive lost schema/origin/nonempty drafts' }
        Core-JsonEqual $script:sixBaseline $archive.fingerprint 'Windows6 GUI snapshot includes every table, row, BLOB and attachment'
        Core-NativeSelect '校验备份文件' $script:windowsSixArchive 'verify-windows6-backup'
        Core-WaitText '备份校验通过' 'verify-windows6-result-tree' | Out-Null
        Capture 'schema6-windows-backup-verified' $script:qaMainHwnd
        Core-AssertClean (Core-Residue 'schema6-backup-cleanup')
    } -Critical
    Core-Scene 'schema6-roundtrip-restores-deleted-nonempty-answer-draft' {
        Stop-OwnedApp; $env:TQ84_APP_STOPPED = 'true'
        $mutation = Core-Python 'mutate' $script:qaDataDir 'schema6-synthetic-mutation-delete-drafts' @('--delete-answer-drafts')
        if ($mutation.deletedAnswerDrafts -lt 1) { throw 'Nonempty answer draft was not actually deleted for restore proof' }
        Core-Restart
        $mutated = Core-Python 'fingerprint' $script:qaDataDir 'schema6-mutated-fingerprint'
        if ($mutated.tables.knowledge_answers.rows -ne 0) { throw 'Expected actual empty draft table before restoring nonempty data' }
        Core-Navigate '客户管理' 'schema6-mutated-customers'
        Core-WaitText $mutation.mutatedName 'schema6-mutated-name-visible' | Out-Null
        Capture 'schema6-mutated-customers-before-restore' $script:qaMainHwnd
        Core-Navigate '数据管理' 'schema6-restore-navigate-data'
        Core-Restore $script:windowsSixArchive 'schema6-normal-restore' 6 6 | Out-Null
        $after = Core-Python 'fingerprint' $script:qaDataDir 'schema6-roundtrip-fingerprint'
        Core-JsonEqual $script:sixBaseline $after 'Schema6 roundtrip restores all old data and the actual nonempty answer drafts'
        Core-Navigate '客户管理' 'schema6-restored-customers'
        $tree = Core-WaitText $mutation.originalName 'schema6-restored-original-name-visible'
        if ((Core-Text $tree).Contains($mutation.mutatedName)) { throw 'Schema6 frontend retained stale customer data after restore' }
        Capture 'schema6-restored-customers-without-restart' $script:qaMainHwnd
    } -Critical
    Save-Json 'compat-six-ledger' $script:coreLedger
}
