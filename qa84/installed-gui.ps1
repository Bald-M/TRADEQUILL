# Disposable QA branch only; never merge this harness into the application.
$ErrorActionPreference = 'Stop'
$PSNativeCommandUseErrorActionPreference = $false
$evidence = Join-Path $PSScriptRoot 'evidence'
New-Item -ItemType Directory -Path $evidence -Force | Out-Null
$config = $env:TQ84_CONFIG | ConvertFrom-Json
$ledger = [ordered]@{
    result = 'UNVERIFIED'; harnessRun = $env:GITHUB_RUN_ID; harnessSha = $env:GITHUB_SHA
    candidateSha = [string]$config.candidate_sha; packageRun = [string]$config.package_run_id
    scope = 'Installed Windows x64 GUI smoke only; not full section 8 acceptance'
    accessibilityMode = 'default'; observations = @(); startedAt = [DateTime]::UtcNow.ToString('o')
}
$script:commandNumber = 0
$script:ownedApp = $null
$script:appPid = 0

function Save-Json($Name, $Value) {
    ConvertTo-Json -InputObject $Value -Depth 60 | Set-Content (Join-Path $evidence "$Name.json") -Encoding utf8
}

function Invoke-Recorded([string]$Program, [string[]]$CommandArgs, [string]$Label, [switch]$AllowFailure, [switch]$Raw) {
    $script:commandNumber++
    $prefix = '{0:D3}-{1}' -f $script:commandNumber, $Label
    $start = [Diagnostics.ProcessStartInfo]::new()
    $start.FileName = (Get-Command $Program -ErrorAction Stop).Source
    $start.UseShellExecute = $false
    $start.RedirectStandardOutput = $true
    $start.RedirectStandardError = $true
    foreach ($token in $CommandArgs) { $start.ArgumentList.Add($token) }
    $tool = [Diagnostics.Process]::new()
    $tool.StartInfo = $start
    if (-not $tool.Start()) { throw "Could not start $Program" }
    $stdoutTask = $tool.StandardOutput.ReadToEndAsync()
    $stderrTask = $tool.StandardError.ReadToEndAsync()
    if (-not $tool.WaitForExit(45000)) {
        $tool.Kill()
        throw "Owned QA tool timed out: $Label"
    }
    $stdout = $stdoutTask.GetAwaiter().GetResult()
    $stderr = $stderrTask.GetAwaiter().GetResult()
    $stdout | Set-Content (Join-Path $evidence "$prefix.stdout.json") -Encoding utf8
    $stderr | Set-Content (Join-Path $evidence "$prefix.stderr.txt") -Encoding utf8
    Save-Json "$prefix-command" @{ program = $Program; args = $CommandArgs; exitCode = $tool.ExitCode }
    Write-Host "$prefix exit=$($tool.ExitCode)"
    if ($tool.ExitCode -ne 0 -and -not $AllowFailure) { throw "$Label failed, exit $($tool.ExitCode): $stderr" }
    if ($Raw) { return $stdout }
    if ($stdout.Trim()) {
        try { return ($stdout | ConvertFrom-Json -Depth 60) }
        catch { if (-not $AllowFailure) { throw "Invalid JSON from $Label" } }
    }
    return $null
}

function Ui([string[]]$CommandArgs, [string]$Label, [switch]$AllowFailure) {
    Invoke-Recorded 'winapp' (@('ui') + $CommandArgs + @('--json')) $Label -AllowFailure:$AllowFailure
}

function Flatten-Elements($Nodes) {
    foreach ($node in @($Nodes)) {
        if ($null -eq $node) { continue }
        if ($node.selector) { $node }
        if ($node.children) { Flatten-Elements $node.children }
        if ($node.elements) { Flatten-Elements $node.elements }
    }
}

function Get-Tree([string]$Label, [long]$Window = 0) {
    $readDeadline = [DateTime]::UtcNow.AddSeconds(5)
    for ($attempt = 0; $attempt -lt 5; $attempt++) {
        try {
            if ($Window) { return (Ui @('inspect', '-w', [string]$Window, '--depth', '30') $Label) }
            return (Ui @('inspect', '-a', [string]$script:appPid, '--depth', '30') $Label)
        } catch {
            # Only refresh a read invalidated by DOM replacement; never repeat a GUI action.
            if ($_.Exception.Message -notmatch '"code"\s*:\s*"stale_element"' -or $attempt -eq 4 -or [DateTime]::UtcNow -ge $readDeadline) { throw }
            Start-Sleep -Milliseconds 300
        }
    }
}

function Unique-Button($Tree, [string]$Name) {
    $matchedButtons = @(Flatten-Elements $Tree.windows.elements | Where-Object {
        $_.name -eq $Name -and $_.type -eq 'Button' -and $_.isEnabled -and -not $_.isOffscreen
    })
    if ($matchedButtons.Count -ne 1) { throw "Expected one visible enabled button '$Name'; found $($matchedButtons.Count)" }
    return $matchedButtons[0]
}

function Capture([string]$Name, [long]$Window) {
    Ui @('screenshot', '-w', [string]$Window, '--capture-screen', '--output', (Join-Path $evidence "$Name.png")) $Name | Out-Null
    $bitmap = [Drawing.Bitmap]::new((Join-Path $evidence "$Name.png"))
    try {
        $colors = [Collections.Generic.HashSet[int]]::new()
        $nonblack = 0; $samples = 0; $brightnessSum = 0.0; $brightnessSquaredSum = 0.0
        for ($x = 0; $x -lt $bitmap.Width; $x += 8) {
            for ($y = 0; $y -lt $bitmap.Height; $y += 8) {
                $pixel = $bitmap.GetPixel($x, $y)
                $colors.Add($pixel.ToArgb()) | Out-Null
                $brightness = [int]$pixel.R + [int]$pixel.G + [int]$pixel.B
                if ($brightness -gt 30) { $nonblack++ }
                $brightnessSum += $brightness
                $brightnessSquaredSum += $brightness * $brightness
                $samples++
            }
        }
        $variance = $brightnessSquaredSum / $samples - [Math]::Pow($brightnessSum / $samples, 2)
        $stats = @{ width = $bitmap.Width; height = $bitmap.Height; sampledColors = $colors.Count; nonblackRatio = $nonblack / $samples; brightnessVariance = $variance }
        Save-Json "$Name-pixels" $stats
        # Pixel checks only reject uniform captures; visible app controls and human review remain required.
        if ($bitmap.Width -lt 200 -or $bitmap.Height -lt 100 -or $colors.Count -lt 20 -or $variance -lt 16) {
            throw "Screenshot is unusable/black: $Name"
        }
    } finally { $bitmap.Dispose() }
}

function Stop-OwnedApp {
    if ($script:ownedApp -and -not $script:ownedApp.HasExited) {
        $script:ownedApp.CloseMainWindow() | Out-Null
        if (-not $script:ownedApp.WaitForExit(5000)) {
            Stop-Process -Id $script:appPid -ErrorAction Stop
            if (-not $script:ownedApp.WaitForExit(10000)) { throw 'Owned app did not exit after bounded termination' }
        }
        $script:ownedApp.Refresh()
        if (-not $script:ownedApp.HasExited) { throw 'Owned app exit is not confirmed; offline data writes prohibited' }
        $ledger.observations += @{ scene = 'owned-app-exit-confirmed'; processId = $script:appPid; exitCode = $script:ownedApp.ExitCode }
    }
}

function Launch-OwnedApp([string]$Exe) {
    $script:ownedApp = Start-Process -FilePath $Exe -PassThru
    $script:appPid = $script:ownedApp.Id
    $deadline = [DateTime]::UtcNow.AddSeconds(45)
    do {
        Start-Sleep -Milliseconds 750
        $script:ownedApp.Refresh()
        if ($script:ownedApp.HasExited) { throw 'Installed application exited before its window appeared' }
    } until ($script:ownedApp.MainWindowHandle -ne 0 -or [DateTime]::UtcNow -gt $deadline)
    if ($script:ownedApp.MainWindowHandle -eq 0) { throw 'No owned top-level app window' }
    $ledger.observations += @{ scene = 'installed-app-launched'; processId = $script:appPid; hwnd = [long]$script:ownedApp.MainWindowHandle }
    Start-Sleep -Seconds 4
    return [long]$script:ownedApp.MainWindowHandle
}

function Cancel-NativePanel([string]$ButtonName, [string]$Scene) {
    $tree = Get-Tree "$Scene-before"
    $button = Unique-Button $tree $ButtonName
    Ui @('invoke', $button.selector, '-a', [string]$script:appPid) "$Scene-open" | Out-Null
    $deadline = [DateTime]::UtcNow.AddSeconds(20)
    do {
        Start-Sleep -Milliseconds 500
        $dialogTree = Get-Tree "$Scene-find-dialog"
        $dialogs = @($dialogTree.windows | Where-Object { $_.className -eq '#32770' })
    } until ($dialogs.Count -eq 1 -or [DateTime]::UtcNow -gt $deadline)
    if ($dialogs.Count -ne 1) { throw "$Scene did not expose exactly one native #32770 dialog" }
    $dialog = $dialogs[0]
    $dialogProcessId = [uint32]0
    [Qa84Window]::GetWindowThreadProcessId([IntPtr][long]$dialog.hwnd, [ref]$dialogProcessId) | Out-Null
    if ($dialogProcessId -ne $script:appPid) { throw 'Native panel is not owned by this installed app process' }
    $nativeTree = Get-Tree "$Scene-native-tree" ([long]$dialog.hwnd)
    $elements = @(Flatten-Elements $nativeTree.windows.elements)
    $fileEdits = @($elements | Where-Object { $_.type -eq 'Edit' -and $_.isEnabled -and -not $_.isOffscreen })
    if ($fileEdits.Count -eq 0) { throw "$Scene has no native editable file control" }
    Capture "$Scene-native-panel" ([long]$dialog.hwnd)
    $cancel = @($elements | Where-Object { $_.type -eq 'Button' -and $_.name -match '^(Cancel|取消)(\(.*\))?$' -and $_.isEnabled })
    if ($cancel.Count -ne 1) { throw "$Scene has ambiguous/missing native Cancel button" }
    Ui @('invoke', $cancel[0].selector, '-w', [string]$dialog.hwnd) "$Scene-cancel" | Out-Null
    Start-Sleep -Seconds 1
    $after = Get-Tree "$Scene-after-cancel"
    if (@($after.windows | Where-Object { $_.className -eq '#32770' }).Count -ne 0) { throw "$Scene native panel remained open" }
    Unique-Button $after $ButtonName | Out-Null
    $ledger.observations += @{ scene = $Scene; result = 'observed-open-and-cancel'; nativeClass = $dialog.className; title = $dialog.title; hwnd = $dialog.hwnd }
}

try {
    if ($ledger.packageRun -notmatch '^\d+$' -or $ledger.candidateSha -notmatch '^[0-9a-f]{40}$') { throw 'Invalid QA config' }
    if (-not [Environment]::Is64BitOperatingSystem -or $env:RUNNER_ARCH -ne 'X64') { throw 'Not a Windows x64 runner' }
    Add-Type -AssemblyName System.Drawing
    Add-Type -TypeDefinition @'
using System;
using System.Runtime.InteropServices;
public static class Qa84Window {
    [DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr hwnd, out uint processId);
}
'@
    $os = Get-CimInstance Win32_OperatingSystem | Select-Object Caption, Version, BuildNumber, OSArchitecture
    Save-Json 'environment' @{ os = $os; runnerOS = $env:RUNNER_OS; runnerArch = $env:RUNNER_ARCH; interactive = [Environment]::UserInteractive }
    $run = Invoke-Recorded 'gh' @('api', "repos/$env:GITHUB_REPOSITORY/actions/runs/$($ledger.packageRun)") 'package-run'
    if ($run.head_sha -ne $ledger.candidateSha -or $run.conclusion -ne 'success' -or $run.path -ne '.github/workflows/package.yml') { throw 'Original package provenance mismatch or run incomplete' }
    $artifacts = Invoke-Recorded 'gh' @('api', "repos/$env:GITHUB_REPOSITORY/actions/runs/$($ledger.packageRun)/artifacts") 'package-artifacts'
    $artifact = @($artifacts.artifacts | Where-Object { $_.name -eq 'TradeQuill-Windows-x64' -and -not $_.expired })
    if ($artifact.Count -ne 1) { throw 'Expected exact original Windows artifact' }
    $ledger.artifact = $artifact[0] | Select-Object id, name, digest, size_in_bytes
    $package = Join-Path $PSScriptRoot 'package'
    $files = @(Get-ChildItem $package -Recurse -File)
    Save-Json 'package-file-hashes' @($files | ForEach-Object { @{ file = $_.Name; size = $_.Length; sha256 = (Get-FileHash $_.FullName -Algorithm SHA256).Hash } })
    $msis = @($files | Where-Object { $_.Extension -eq '.msi' })
    if ($msis.Count -ne 1) { throw 'Expected exactly one downloaded MSI' }
    $data = Join-Path ([Environment]::GetFolderPath('ApplicationData')) 'com.tradequill.desktop'
    if (Test-Path $data) { throw 'Fresh hosted profile unexpectedly contains app data; refusing to reuse it' }
    $installLog = Join-Path $evidence 'msi-install.log'
    $install = Start-Process msiexec.exe -ArgumentList @('/i', ('"' + $msis[0].FullName + '"'), '/qn', '/norestart', '/L*v', ('"' + $installLog + '"')) -Wait -PassThru
    $ledger.installerExitCode = $install.ExitCode
    if ($install.ExitCode -notin @(0, 3010)) { throw "MSI installation failed: $($install.ExitCode)" }
    $installDirLines = @(Select-String -Path $installLog -Pattern '^Property\(S\): INSTALLDIR = (.+)$')
    if ($installDirLines.Count -eq 0) { throw 'Actual INSTALLDIR not found in installer log' }
    $installDir = $installDirLines[-1].Matches[0].Groups[1].Value.Trim()
    $executables = @(Get-ChildItem -LiteralPath $installDir -Filter '*.exe' -File)
    if ($executables.Count -ne 1) { throw 'Installed directory does not contain exactly one app executable' }
    $exe = $executables[0]
    Save-Json 'installed-executable' @{ discoveredFrom = 'MSI Property(S) INSTALLDIR'; path = $exe.FullName; sha256 = (Get-FileHash $exe.FullName).Hash; version = $exe.VersionInfo.FileVersion }
    $cliVersion = Invoke-Recorded 'winapp' @('--version') 'winapp-version' -Raw
    if ($cliVersion -notmatch '\b0\.8\.0\b') { throw 'WinAppCLI is not the pinned 0.8.0 version' }
    $mainHwnd = Launch-OwnedApp $exe.FullName
    $ledger.appPid = $script:appPid; $ledger.mainHwnd = $mainHwnd
    Ui @('status', '-a', [string]$script:appPid) 'default-status' | Out-Null
    $tree = Get-Tree 'default-ui-tree'
    Capture 'default-window' $mainHwnd
    $dataButtons = @(Flatten-Elements $tree.windows.elements | Where-Object { $_.name -eq '数据管理' -and $_.type -eq 'Button' -and $_.isEnabled })
    $defaultWaitStarted = [DateTime]::UtcNow
    $defaultDeadline = $defaultWaitStarted.AddSeconds(40)
    while ($dataButtons.Count -ne 1 -and [DateTime]::UtcNow -lt $defaultDeadline) {
        Start-Sleep -Seconds 2
        $tree = Get-Tree 'default-wait-for-rendered-ui'
        $dataButtons = @(Flatten-Elements $tree.windows.elements | Where-Object { $_.name -eq '数据管理' -and $_.type -eq 'Button' -and $_.isEnabled })
    }
    $ledger.observations += @{ scene = 'default-accessibility-bounded-wait'; result = $(if ($dataButtons.Count -eq 1) { 'data-management-button-observed' } else { 'missing-or-ambiguous-data-button' }); matches = $dataButtons.Count; additionalSeconds = ([DateTime]::UtcNow - $defaultWaitStarted).TotalSeconds }
    Capture 'default-window-after-bounded-wait' $mainHwnd
    if ($dataButtons.Count -ne 1) {
        $ledger.observations += @{ scene = 'default-accessibility'; result = 'missing-or-ambiguous-data-button'; matches = $dataButtons.Count }
        Stop-OwnedApp
        $previousArguments = $env:WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS
        try {
            $env:WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS = '--force-renderer-accessibility'
            $mainHwnd = Launch-OwnedApp $exe.FullName
        } finally { $env:WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS = $previousArguments }
        $ledger.accessibilityMode = 'process-local --force-renderer-accessibility diagnostic'
        $ledger.appPid = $script:appPid; $ledger.mainHwnd = $mainHwnd
        $tree = Get-Tree 'flagged-ui-tree'
        Capture 'flagged-window' $mainHwnd
    }
    $navigate = Unique-Button $tree '数据管理'
    Ui @('invoke', $navigate.selector, '-a', [string]$script:appPid) 'navigate-data-management' | Out-Null
    Start-Sleep -Seconds 1
    $tree = Get-Tree 'data-management-tree'
    foreach ($buttonName in @('创建备份', '校验备份文件', '从备份恢复')) { Unique-Button $tree $buttonName | Out-Null }
    Capture 'data-management-window' $mainHwnd
    $webview = @(Get-CimInstance Win32_Process -Filter "ParentProcessId=$($script:appPid)" | Where-Object { $_.Name -eq 'msedgewebview2.exe' } | ForEach-Object {
        @{ processId = $_.ProcessId; parentProcessId = $_.ParentProcessId; version = (Get-Item -LiteralPath $_.ExecutablePath).VersionInfo.FileVersion }
    })
    Save-Json 'webview2-children' $webview
    if ($webview.Count -eq 0 -or -not (Test-Path (Join-Path $data 'tradequill.sqlite3'))) { throw 'Missing observed WebView2 child or initialized local database' }
    Cancel-NativePanel '创建备份' 'save-backup'
    Cancel-NativePanel '校验备份文件' 'open-backup'
    Capture 'after-native-panel-cancellations' $mainHwnd
    if ($config.suite -eq 'core') {
        . (Join-Path $PSScriptRoot 'core-scenes.ps1')
        $ledger.scope = 'Installed Windows core section 8 scenes; each requires screenshot review; advanced scenes separate'
        Invoke-CoreScenes $data $exe.FullName $mainHwnd
    }
    if ($config.suite -eq 'expiry') {
        . (Join-Path $PSScriptRoot 'core-scenes.ps1')
        . (Join-Path $PSScriptRoot 'expiry-scenes.ps1')
        $ledger.scope = 'Real 15-minute installed-GUI token expiry only; other advanced scenes separate'
        Invoke-ExpiryScenes $data $exe.FullName $mainHwnd
    }
    if ($config.suite -eq 'compat-six') {
        . (Join-Path $PSScriptRoot 'core-scenes.ps1')
        . (Join-Path $PSScriptRoot 'compat-six-scenes.ps1')
        $ledger.scope = 'Targeted installed schema6 compatibility and nonempty-draft roundtrip; historical schema5 matrix separate'
        Invoke-CompatSixScenes $data $exe.FullName $mainHwnd
    }
    $ledger.result = switch ([string]$config.suite) {
        'core' { 'CORE_OBSERVED_PENDING_SCREENSHOT_REVIEW' }
        'expiry' { 'EXPIRY_OBSERVED_PENDING_SCREENSHOT_REVIEW' }
        'compat-six' { 'SCHEMA6_COMPAT_OBSERVED_PENDING_SCREENSHOT_REVIEW' }
        default { 'SMOKE_OBSERVED_PENDING_SCREENSHOT_REVIEW' }
    }
} catch {
    $ledger.error = $_.Exception.Message
    Write-Error $_ -ErrorAction Continue
} finally {
    try { Stop-OwnedApp } catch { $ledger.cleanupError = $_.Exception.Message; $ledger.result = 'UNVERIFIED' }
    $ledger.finishedAt = [DateTime]::UtcNow.ToString('o')
    Save-Json 'smoke-ledger' $ledger
    # Retain task paths and hashes while removing the disposable OS account's username.
    foreach ($file in Get-ChildItem $evidence -Recurse -File | Where-Object { $_.Extension -in @('.json', '.txt', '.log') }) {
        $content = Get-Content -LiteralPath $file.FullName -Raw
        if ($null -eq $content) { continue }
        foreach ($pattern in @('(?i)[A-Z]:\\Users\\[^\\\r\n" ]+', '(?i)[A-Z]:\\\\Users\\\\[^\\\r\n" ]+')) {
            $content = [Regex]::Replace($content, $pattern, '<QA_PROFILE>')
        }
        Set-Content -LiteralPath $file.FullName -Value $content -Encoding utf8
    }
}
if ($ledger.result -notin @('SMOKE_OBSERVED_PENDING_SCREENSHOT_REVIEW', 'CORE_OBSERVED_PENDING_SCREENSHOT_REVIEW', 'EXPIRY_OBSERVED_PENDING_SCREENSHOT_REVIEW', 'SCHEMA6_COMPAT_OBSERVED_PENDING_SCREENSHOT_REVIEW')) { exit 1 }
