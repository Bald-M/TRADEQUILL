# Disposable installed-GUI acceptance. All business operations use the real UI.
function Core-JsonEqual($Expected, $Actual, [string]$Label) {
    # Python emits deterministic table/column/row/BLOB/attachment fingerprints.
    $left = ConvertTo-Json -InputObject $Expected -Depth 60 -Compress
    $right = ConvertTo-Json -InputObject $Actual -Depth 60 -Compress
    if ($left -cne $right) { throw "Fingerprint mismatch: $Label" }
}

function Core-Python([string]$Operation, [string]$Path, [string]$Label, [string[]]$Extra = @()) {
    Invoke-Recorded 'python' (@((Join-Path $PSScriptRoot 'data-evidence.py'), $Operation, $Path) + $Extra) $Label
}

function Core-Text($Tree) {
    # WebView2 exposes inline React strings and interpolated numbers as separate Text nodes.
    $runs = (@(Flatten-Elements $Tree.windows.elements) | ForEach-Object { $_.name }) -join ' '
    [Regex]::Replace($runs, '\s+', ' ').Trim()
}

function Core-WaitText([string]$Text, [string]$Label, [int]$Seconds = 35) {
    $deadline = [DateTime]::UtcNow.AddSeconds($Seconds)
    do {
        $tree = Get-Tree $Label
        if ((Core-Text $tree).Contains($Text)) { return $tree }
        Start-Sleep -Milliseconds 700
    } until ([DateTime]::UtcNow -gt $deadline)
    throw "Visible UI text not observed: $Text"
}

function Core-InvokeButton([string]$Name, [string]$Label) {
    $tree = Get-Tree "$Label-before"
    $buttons = @(Flatten-Elements $tree.windows.elements | Where-Object { $_.name -eq $Name -and $_.type -eq 'Button' -and $_.isEnabled })
    if ($buttons.Count -ne 1) { throw "Expected unique enabled button: $Name" }
    if ($buttons[0].isOffscreen) {
        Ui @('scroll-into-view', $buttons[0].selector, '-a', [string]$script:appPid) "$Label-scroll" | Out-Null
        $tree = Get-Tree "$Label-visible"
    }
    $button = Unique-Button $tree $Name
    Ui @('invoke', $button.selector, '-a', [string]$script:appPid) $Label | Out-Null
}

function Core-Navigate([string]$Name, [string]$Label) {
    Core-InvokeButton $Name $Label
    Start-Sleep -Milliseconds 500
}

function Core-NativeSelect([string]$Trigger, [string]$Path, [string]$Label, [switch]$Save) {
    Core-InvokeButton $Trigger "$Label-trigger"
    $deadline = [DateTime]::UtcNow.AddSeconds(20)
    do {
        Start-Sleep -Milliseconds 500
        $tree = Get-Tree "$Label-find-native"
        $dialogs = @($tree.windows | Where-Object { $_.className -eq '#32770' })
    } until ($dialogs.Count -eq 1 -or [DateTime]::UtcNow -gt $deadline)
    if ($dialogs.Count -ne 1) { throw 'Expected one actual native file dialog' }
    $window = [long]$dialogs[0].hwnd
    $dialogProcessId = [uint32]0
    [Qa84Window]::GetWindowThreadProcessId([IntPtr]$window, [ref]$dialogProcessId) | Out-Null
    if ($dialogProcessId -ne $script:appPid) { throw 'File panel is not owned by the exact installed app PID' }
    $tree = Get-Tree "$Label-native-tree" $window
    $elements = @(Flatten-Elements $tree.windows.elements)
    # Only the File name Edit; native search/address edits are separate controls.
    $edits = @($elements | Where-Object { $_.type -eq 'Edit' -and $_.name -match '^File name:?' -and $_.isEnabled })
    if ($edits.Count -ne 1) { throw 'Native File name field is not uniquely exposed' }
    Capture "$Label-native-panel" $window
    if ($Save) {
        # IFileSaveDialog did not commit its cached filename after UIA SetValue alone.
        Ui @('focus', $edits[0].selector, '-w', [string]$window) "$Label-native-filename-focus" | Out-Null
        Ui @('send-keys', 'ctrl+a', '-w', [string]$window, '--via', 'send-input') "$Label-native-select-filename" | Out-Null
        # Use one native paste: per-character input was truncated by this filename provider.
        # This is only the disposable runner's clipboard, never an OSC52/local clipboard transfer.
        try {
            Set-Clipboard -Value $Path -AsOSC52:$false -ErrorAction Stop
            Ui @('send-keys', 'ctrl+v', '-w', [string]$window, '--via', 'send-input') "$Label-native-paste-path" | Out-Null
            $readback = Ui @('get-value', $edits[0].selector, '-w', [string]$window) "$Label-native-path-readback"
            if ($readback.text -ne $Path) { throw 'Native Save filename did not match the intended synthetic task path' }
        } finally { Set-Clipboard -Value '' -AsOSC52:$false -ErrorAction Stop }
        Ui @('send-keys', 'enter', '-w', [string]$window, '--via', 'send-input') "$Label-native-save-enter" | Out-Null
        return
    }
    Ui @('set-value', $edits[0].selector, $Path, '-w', [string]$window) "$Label-native-path" | Out-Null
    $readback = Ui @('get-value', $edits[0].selector, '-w', [string]$window) "$Label-native-path-readback"
    if ($readback.text -ne $Path) { throw 'Native Open filename did not match the intended synthetic task path' }
    $tree = Get-Tree "$Label-native-filled" $window
    $nativeName = 'Open'
    # The observed native tree also names ComboBox dropdown arrows "Open".
    $submitButtons = @(Flatten-Elements $tree.windows.elements | Where-Object {
        $_.name -eq $nativeName -and $_.type -eq 'Button' -and $_.className -eq 'Button' -and $_.isEnabled -and -not $_.isOffscreen
    })
    if ($submitButtons.Count -ne 1) { throw 'Native submit button is ambiguous/missing' }
    $submit = $submitButtons[0]
    Ui @('invoke', $submit.selector, '-w', [string]$window) "$Label-native-submit" | Out-Null
}

function Core-Residue([string]$Label) {
    $result = [ordered]@{}
    foreach ($name in @('.backup-staging', '.restore-staging', '.restore-previous')) {
        $path = Join-Path $script:qaDataDir $name
        $result[$name] = @((Get-ChildItem -LiteralPath $path -Force -ErrorAction SilentlyContinue)).Count
    }
    $result.journalPresent = Test-Path (Join-Path $script:qaDataDir 'restore-journal.json')
    $result.safety = @(Get-ChildItem (Join-Path $script:qaDataDir 'safety-backups') -Filter '*.tqbackup' -File -ErrorAction SilentlyContinue | Sort-Object Name | ForEach-Object {
        @{ name = $_.Name; sha256 = (Get-FileHash $_.FullName).Hash }
    })
    Save-Json $Label $result
    return $result
}

function Core-AssertClean($Residue) {
    foreach ($name in @('.backup-staging', '.restore-staging', '.restore-previous')) {
        if ($Residue[$name] -ne 0) { throw "Unexpected staging residue: $name" }
    }
    if ($Residue.journalPresent) { throw 'Unexpected restore journal residue' }
}

function Core-PrepareRestore([string]$Path, [string]$Label) {
    Core-NativeSelect '从备份恢复' $Path $Label
    $tree = Core-WaitText '确认恢复备份' "$Label-confirm-tree"
    Capture "$Label-confirmation" $script:qaMainHwnd
    $focusDeadline = [DateTime]::UtcNow.AddSeconds(3)
    do {
        $focus = Ui @('get-focused', '-w', [string]$script:qaMainHwnd) "$Label-default-focus"
        if ($focus.hasFocus) { break }
        Start-Sleep -Milliseconds 400
    } until ([DateTime]::UtcNow -gt $focusDeadline)
    $script:lastRestoreFocus = $focus
    $script:coreLedger.focusObservations += @{ label = $Label; hasFocus = $focus.hasFocus; name = $focus.element.name; result = $(if ($focus.hasFocus -and $focus.element.name -eq '取消') { 'UIA_CANCEL_OBSERVED' } else { 'UNVERIFIED_BY_UIA_CHECK_REAL_ENTER_SCENE' }) }
    return $tree
}

function Core-Restore([string]$Path, [string]$Label, [int]$SourceSchema = 5, [int]$TargetSchema = 5) {
    $tree = Core-PrepareRestore $Path $Label
    if ($SourceSchema -lt $TargetSchema -and -not (Core-Text $tree).Contains("将升级到 schema $TargetSchema")) { throw 'Legacy migration target is not shown' }
    $before = Core-Residue "$Label-before-confirm"
    $preReplacement = Core-Python 'fingerprint' $script:qaDataDir "$Label-before-safety-fingerprint" @('--projection')
    Core-InvokeButton '替换为此备份' "$Label-confirm"
    Core-WaitText '备份恢复成功' "$Label-result-tree" | Out-Null
    Core-WaitText '工作空间已重新连接' "$Label-reconnected-tree" | Out-Null
    $after = Core-Residue "$Label-after-confirm"
    Core-AssertClean $after
    $newSafety = @($after.safety | Where-Object { $_.name -notin @($before.safety.name) })
    if ($newSafety.Count -ne 1 -or $after.safety.Count -gt 3) { throw 'Expected one new verified safety archive and retention <=3' }
    $safetyPath = Join-Path (Join-Path $script:qaDataDir 'safety-backups') $newSafety[0].name
    $safety = Core-Python 'archive' $safetyPath "$Label-safety-archive"
    if (-not $safety.fingerprint.healthy) { throw 'Safety archive DB integrity failed' }
    Core-JsonEqual $preReplacement $safety.fingerprint 'Every safety archive must equal the complete pre-replacement data, excluding pending previews'
    Capture "$Label-result" $script:qaMainHwnd
    return $safety
}

function Core-Restart {
    $script:qaMainHwnd = Launch-OwnedApp $script:qaExe
    Core-WaitText '数据管理' 'core-restart-ready' 45 | Out-Null
    Core-Navigate '数据管理' 'core-restart-navigate-data'
    $env:TQ84_APP_STOPPED = 'false'
}

function Core-Scene([string]$Name, [scriptblock]$Action, [switch]$Critical) {
    $entry = [ordered]@{ scene = $Name; startedAt = [DateTime]::UtcNow.ToString('o'); result = 'UNVERIFIED' }
    try {
        & $Action | Out-Null
        $entry.result = 'OBSERVED_PENDING_SCREENSHOT_REVIEW'
    } catch {
        $entry.error = $_.Exception.Message
        Write-Warning "$Name failed: $($entry.error)"
        try { Capture "$Name-failure" $script:qaMainHwnd } catch { $entry.captureError = $_.Exception.Message }
        if ($Critical) { throw }
    } finally {
        $entry.finishedAt = [DateTime]::UtcNow.ToString('o')
        $script:coreLedger.scenes += $entry
        Save-Json 'core-ledger' $script:coreLedger
    }
}

function Invoke-CoreScenes([string]$DataDir, [string]$Exe, [long]$MainHwnd) {
    $script:qaDataDir = $DataDir; $script:qaExe = $Exe; $script:qaMainHwnd = $MainHwnd
    $script:taskRoot = Join-Path $env:RUNNER_TEMP "tradequill-84-$env:GITHUB_RUN_ID"
    New-Item -ItemType Directory -Path $script:taskRoot -Force | Out-Null
    @{ profile = 'fresh-disposable-hosted-Windows-profile'; run = $env:GITHUB_RUN_ID } | ConvertTo-Json | Set-Content (Join-Path $script:taskRoot 'owned-profile.json')
    $env:TQ84_DATA_DIR = $DataDir; $env:TQ84_TASK_ROOT = $script:taskRoot; $env:TQ84_APP_STOPPED = 'false'
    $script:coreLedger = [ordered]@{ candidateSha = $ledger.candidateSha; packageRun = $ledger.packageRun; harnessRun = $env:GITHUB_RUN_ID; scenes = @(); focusObservations = @(); fixtureOrigin = 'synthetic test inputs, not GUI/cross-platform origin proof' }
    $fixtures = Join-Path $PSScriptRoot 'fixtures'
    $fixtureProvenance = Get-Content (Join-Path $fixtures 'provenance.json') -Raw | ConvertFrom-Json
    foreach ($property in $fixtureProvenance.files.PSObject.Properties) {
        $fixture = Join-Path $fixtures $property.Name
        if ((Get-FileHash $fixture).Hash.ToLowerInvariant() -ne $property.Value.sha256) { throw "Synthetic fixture hash mismatch: $($property.Name)" }
    }
    $portable = Join-Path $evidence 'portable'
    New-Item -ItemType Directory -Path $portable -Force | Out-Null
    $script:windowsArchive = Join-Path $portable 'windows-generated.tqbackup'
    Core-Scene 'legacy-schema4-seed-upgrade5' {
        Core-Restore (Join-Path $fixtures 'full-schema4.tqbackup') 'seed-schema4' 4 | Out-Null
        $check = Core-Python 'legacy' $script:qaDataDir 'seed-schema4-preserved' @('--archive', (Join-Path $fixtures 'full-schema4.tqbackup'))
        if (@($check.failures).Count) { throw 'Legacy schema4 rows/BLOBs/history not preserved' }
    } -Critical
    if ($config.mac_archive) {
        Core-Scene 'genuine-macos-gui-archive-restored-on-windows' {
            if ([string]$config.mac_archive -notmatch '^[A-Za-z0-9._-]+\.tqbackup$' -or [string]$config.mac_archive_sha256 -notmatch '^[0-9a-f]{64}$') { throw 'Invalid genuine Mac archive config' }
            $macPath = Join-Path (Join-Path $PSScriptRoot 'input') ([string]$config.mac_archive)
            $mac = Core-Python 'archive' $macPath 'genuine-mac-archive-source'
            if ($mac.sha256 -ne $config.mac_archive_sha256 -or $mac.manifest.sourcePlatform -ne 'macos') { throw 'Genuine Mac archive provenance mismatch' }
            Core-Restore $macPath 'mac-to-windows' $mac.manifest.schemaVersion | Out-Null
            Core-JsonEqual $mac.fingerprint (Core-Python 'fingerprint' $script:qaDataDir 'mac-to-windows-restored-fingerprint') 'Genuine macOS GUI archive restored to Windows'
            if ((Get-FileHash $macPath).Hash.ToLowerInvariant() -ne $config.mac_archive_sha256) { throw 'Source Mac archive bytes changed' }
        } -Critical
    }
    Core-Scene 'normal-windows-gui-backup-and-verify' {
        Stop-OwnedApp; $env:TQ84_APP_STOPPED = 'true'
        $noise = Core-Python 'noise' $script:qaDataDir 'backup-synthetic-exclusion-probes'
        if (-not $noise.deletedMarkerPresentInLiveFile) { throw 'Deleted-content probe is absent from original database bytes; exclusion unproved' }
        Core-Restart
        $script:baseline = Core-Python 'fingerprint' $script:qaDataDir 'baseline-backup-projection' @('--projection')
        $live = Core-Python 'fingerprint' $script:qaDataDir 'baseline-including-preview'
        if ($live.tables.knowledge_import_previews.rows -ne 1) { throw 'Pending preview probe did not survive startup' }
        Core-NativeSelect '创建备份' $script:windowsArchive 'create-windows-backup' -Save
        Core-WaitText '备份已完成' 'create-windows-result-tree' | Out-Null
        $archive = Core-Python 'archive' $script:windowsArchive 'windows-generated-archive'
        if ($archive.manifest.sourcePlatform -ne 'windows' -or -not $archive.excludedMarkersAbsent) { throw 'Incorrect GUI archive origin or excluded content leaked' }
        Core-JsonEqual $script:baseline $archive.fingerprint 'GUI backup matches all live tables except intentionally-cleared pending previews'
        Core-NativeSelect '校验备份文件' $script:windowsArchive 'verify-windows-backup'
        Core-WaitText '备份校验通过' 'verify-windows-result-tree' | Out-Null
        Capture 'windows-backup-verified' $script:qaMainHwnd
        Core-AssertClean (Core-Residue 'backup-cleanup')
    } -Critical
    Core-Scene 'normal-restore-all-tables-blobs-attachments-and-live-ui' {
        Stop-OwnedApp; $env:TQ84_APP_STOPPED = 'true'
        $script:mutation = Core-Python 'mutate' $script:qaDataDir 'synthetic-current-mutation'
        Core-Restart
        Core-Navigate '客户管理' 'mutated-customer-page'
        Core-WaitText $script:mutation.mutatedName 'mutated-name-visible' | Out-Null
        Capture 'mutated-customer-before-restore' $script:qaMainHwnd
        Core-Navigate '数据管理' 'restore-navigate-data'
        $mutatedProjection = Core-Python 'fingerprint' $script:qaDataDir 'mutated-backup-projection' @('--projection')
        $safety = Core-Restore $script:windowsArchive 'normal-restore-windows'
        Core-JsonEqual $mutatedProjection $safety.fingerprint 'Safety archive equals complete pre-restore state, excluding preview'
        $after = Core-Python 'fingerprint' $script:qaDataDir 'normal-restore-fingerprint'
        Core-JsonEqual $script:baseline $after 'All restored tables/BLOBs/attachment bytes'
        Core-Navigate '客户管理' 'restored-customer-page'
        $tree = Core-WaitText $script:mutation.originalName 'restored-original-name-visible'
        if ((Core-Text $tree).Contains($script:mutation.mutatedName)) { throw 'Frontend retained mutated customer after restore' }
        Capture 'restored-customers-without-restart' $script:qaMainHwnd
        Core-Navigate '数据管理' 'repeat-navigate-data'
    } -Critical
    Core-Scene 'repeat-restore-safety-retains-newest-three' {
        $written = @()
        for ($attempt = 1; $attempt -le 4; $attempt++) {
            $safety = Core-Restore $script:windowsArchive "repeat-$attempt"
            $written += $safety.fileName
            $after = Core-Python 'fingerprint' $script:qaDataDir "repeat-$attempt-fingerprint"
            Core-JsonEqual $script:baseline $after "Repeat restore $attempt"
        }
        $residue = Core-Residue 'repeat-final-residue'
        if ($residue.safety.Count -ne 3) { throw 'Expected exactly three retained safety backups after >=4 repetitions' }
        Core-JsonEqual @($written[-3..-1] | Sort-Object) @($residue.safety.name | Sort-Object) 'Retained safety archives must be the newest three produced'
        foreach ($backup in $residue.safety) { Core-Python 'archive' (Join-Path (Join-Path $script:qaDataDir 'safety-backups') $backup.name) 'retained-safety-verified' | Out-Null }
    }
    foreach ($version in @(2, 3)) {
        Core-Scene "legacy-schema$version-upgrade5" {
            $path = Join-Path $fixtures "legacy-$version.tqbackup"
            Core-Restore $path "legacy$version" $version | Out-Null
            $check = Core-Python 'legacy' $script:qaDataDir "legacy$version-preserved" @('--archive', $path)
            if (@($check.failures).Count) { throw "Legacy schema$version data not preserved" }
        }
    }
    Core-Scene 'return-to-current-windows-backup' {
        Core-Restore $script:windowsArchive 'return-current' | Out-Null
        Core-JsonEqual $script:baseline (Core-Python 'fingerprint' $script:qaDataDir 'return-current-fingerprint') 'Return to current backup'
    } -Critical
    foreach ($file in @('future-schema', 'truncated', 'modified-database', 'wrong-hash', 'unlisted', 'traversal', 'schema-mismatch', 'foreign-product', 'foreign-database', 'ordinary', 'raw-sqlite')) {
        Core-Scene "reject-$file" {
            $before = Core-Python 'fingerprint' $script:qaDataDir "$file-before-fingerprint"
            $beforeResidue = Core-Residue "$file-before-residue"
            Core-NativeSelect '从备份恢复' (Join-Path $fixtures "$file.tqbackup") "reject-$file"
            $tree = Core-WaitText '备份未通过校验或无法读取' "$file-rejection-tree"
            if ($file -eq 'future-schema' -and (Core-Text $tree) -notmatch '更新版本|升级应用') { throw 'Future schema did not show upgrade rejection' }
            Capture "$file-rejected" $script:qaMainHwnd
            Core-JsonEqual $before (Core-Python 'fingerprint' $script:qaDataDir "$file-after-fingerprint") "Rejected $file leaves every table/BLOB/attachment unchanged"
            $afterResidue = Core-Residue "$file-after-residue"
            Core-AssertClean $afterResidue
            Core-JsonEqual $beforeResidue.safety $afterResidue.safety 'Rejected archive must not create/prune safety backups'
        }
    }
    Core-Scene 'confirmation-default-cancel-and-escape' {
        foreach ($method in @('enter', 'cancel', 'escape')) {
            $before = Core-Python 'fingerprint' $script:qaDataDir "$method-before-fingerprint"
            $beforeResidue = Core-Residue "$method-before-residue"
            Core-PrepareRestore $script:windowsArchive "$method-prepare" | Out-Null
            if ($method -eq 'cancel') { Core-InvokeButton '取消' 'confirmation-cancel' }
            else { Ui @('send-keys', $method, '-w', [string]$script:qaMainHwnd, '--via', 'send-input') "confirmation-$method" | Out-Null }
            Start-Sleep -Seconds 1
            $tree = Get-Tree "$method-after-tree"
            if ((Core-Text $tree).Contains('确认恢复备份')) { throw 'Confirmation remained after cancel/Escape' }
            Unique-Button $tree '从备份恢复' | Out-Null
            $afterResidue = Core-Residue "$method-after-residue"
            Core-AssertClean $afterResidue
            Core-JsonEqual $beforeResidue.safety $afterResidue.safety 'Cancel must not create safety backup'
            Core-JsonEqual $before (Core-Python 'fingerprint' $script:qaDataDir "$method-after-fingerprint") 'Cancel/Escape keeps current data'
            Capture "$method-after" $script:qaMainHwnd
        }
    }
    Core-Scene 'themes-minimum-window-and-scrollable-confirmation' {
        Add-Type -TypeDefinition @'
using System;
using System.Runtime.InteropServices;
public struct Qa84Rect { public int Left, Top, Right, Bottom; }
public static class Qa84Size {
    [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr hwnd, out Qa84Rect rect);
    [DllImport("user32.dll")] public static extern bool GetClientRect(IntPtr hwnd, out Qa84Rect rect);
    [DllImport("user32.dll")] public static extern uint GetDpiForWindow(IntPtr hwnd);
    [DllImport("user32.dll")] public static extern IntPtr SetThreadDpiAwarenessContext(IntPtr context);
    [DllImport("user32.dll")] public static extern bool MoveWindow(IntPtr hwnd, int x, int y, int width, int height, bool repaint);
}
'@
        $previousDpiContext = [Qa84Size]::SetThreadDpiAwarenessContext([IntPtr](-4))
        if ($previousDpiContext -eq [IntPtr]::Zero) { throw 'Could not establish per-monitor-aware QA coordinates' }
        $original = [Qa84Rect]::new(); $client = [Qa84Rect]::new()
        try {
            if (-not [Qa84Size]::GetWindowRect([IntPtr]$script:qaMainHwnd, [ref]$original) -or -not [Qa84Size]::GetClientRect([IntPtr]$script:qaMainHwnd, [ref]$client)) { throw 'Could not read owned app outer/client bounds' }
            $dpi = [Qa84Size]::GetDpiForWindow([IntPtr]$script:qaMainHwnd)
            if ($dpi -eq 0) { throw 'Could not read owned window DPI' }
            $outerWidth = [int][Math]::Round(900 * $dpi / 96.0) + ($original.Right - $original.Left) - ($client.Right - $client.Left)
            $outerHeight = [int][Math]::Round(600 * $dpi / 96.0) + ($original.Bottom - $original.Top) - ($client.Bottom - $client.Top)
            if (-not [Qa84Size]::MoveWindow([IntPtr]$script:qaMainHwnd, 10, 10, $outerWidth, $outerHeight, $true)) { throw 'Could not resize owned app client to logical minimum' }
            Start-Sleep -Milliseconds 700
            $minimum = [Qa84Rect]::new(); $minimumClient = [Qa84Rect]::new()
            [Qa84Size]::GetWindowRect([IntPtr]$script:qaMainHwnd, [ref]$minimum) | Out-Null
            if (-not [Qa84Size]::GetClientRect([IntPtr]$script:qaMainHwnd, [ref]$minimumClient)) { throw 'Could not read resized client bounds' }
            $dpi = [Qa84Size]::GetDpiForWindow([IntPtr]$script:qaMainHwnd)
            $logicalWidth = ($minimumClient.Right - $minimumClient.Left) * 96.0 / $dpi
            $logicalHeight = ($minimumClient.Bottom - $minimumClient.Top) * 96.0 / $dpi
            Save-Json 'minimum-window-bounds' @{ outerWidth = $minimum.Right - $minimum.Left; outerHeight = $minimum.Bottom - $minimum.Top; clientLogicalWidth = $logicalWidth; clientLogicalHeight = $logicalHeight; windowDpi = $dpi }
            if ([Math]::Abs($logicalWidth - 900) -gt 1 -or [Math]::Abs($logicalHeight - 600) -gt 1) { throw 'Actual logical client minimum was not 900x600' }
            Core-InvokeButton '切换到深色主题' 'switch-dark-theme'
            Core-WaitText '切换到浅色主题' 'dark-theme-tree' | Out-Null
            Capture 'minimum-dark-data-management' $script:qaMainHwnd
            $tree = Core-PrepareRestore $script:windowsArchive 'minimum-dark-confirmation'
            $confirm = @(Flatten-Elements $tree.windows.elements | Where-Object { $_.name -eq '替换为此备份' -and $_.type -eq 'Button' -and $_.isEnabled })
            if ($confirm.Count -ne 1) { throw 'Confirmation action not exposed at minimum size' }
            Ui @('scroll-into-view', $confirm[0].selector, '-a', [string]$script:appPid) 'minimum-confirmation-scroll-to-actions' | Out-Null
            $tree = Get-Tree 'minimum-confirmation-visible-actions'
            Unique-Button $tree '替换为此备份' | Out-Null
            Unique-Button $tree '取消' | Out-Null
            Capture 'minimum-dark-confirmation-actions' $script:qaMainHwnd
            Ui @('send-keys', 'escape', '-a', [string]$script:appPid, '--via', 'send-input') 'minimum-confirmation-escape' | Out-Null
            Start-Sleep -Milliseconds 700
            Core-InvokeButton '切换到浅色主题' 'switch-light-theme'
            Core-WaitText '切换到深色主题' 'light-theme-tree' | Out-Null
            Capture 'minimum-light-data-management' $script:qaMainHwnd
            Core-AssertClean (Core-Residue 'minimum-confirmation-cancel-residue')
        } finally {
            if ($original.Right -gt $original.Left) { [Qa84Size]::MoveWindow([IntPtr]$script:qaMainHwnd, $original.Left, $original.Top, ($original.Right - $original.Left), ($original.Bottom - $original.Top), $true) | Out-Null }
            [Qa84Size]::SetThreadDpiAwarenessContext($previousDpiContext) | Out-Null
        }
    }
    Save-Json 'core-ledger' $script:coreLedger
    $failed = @($script:coreLedger.scenes | Where-Object { $_.result -ne 'OBSERVED_PENDING_SCREENSHOT_REVIEW' })
    if ($failed.Count) { throw "$($failed.Count) core scenes remain failed/unverified; inspect core-ledger" }
}
