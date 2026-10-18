# seed-data.ps1 - write a SYNTHETIC verification data root for populated screenshots.
#
#   .\seed-data.ps1                     # .runtime/verify/data/seeded, welcome off
#   .\seed-data.ps1 -ShowWelcome        # same root, general.show_welcome = true
#   .\seed-data.ps1 -Root .runtime/verify/data/seeded-welcome -ShowWelcome
#
# It writes a contract-shape config.v2.json (schema 1, the host's shipped document
# shape) and a synthetic history.v2.jsonl journal (quarantine header + consent
# provenance header + JSON records, the stet-store history format).
#
# SAFETY: the target must resolve inside <workspace>/.runtime/verify/data/. It
# refuses anything else, so it can never seed the dev profile or the owner's real
# %LOCALAPPDATA% profile. All history text is synthetic; the only values taken
# from the existing dev profile are the backend/model PATHS (configuration, not
# user text), and only when .runtime/p3-desktop/settings.json exists. Each path's
# unavailable flag is measured, not assumed.

[CmdletBinding()]
param(
    [string]$Root = '.runtime/verify/data/seeded',
    [switch]$ShowWelcome,
    # Fresh-profile welcome evidence: history consent OFF (the shipped default).
    [switch]$HistoryOff
)

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'
. "$PSScriptRoot\window.ps1"

$workspace = Get-WorkspaceRoot
$allowedBase = [System.IO.Path]::GetFullPath((Join-Path $workspace '.runtime/verify/data'))
$rootPath = [System.IO.Path]::GetFullPath((Resolve-VerifyPath $Root)).TrimEnd('\')
if (-not ($rootPath.Equals($allowedBase, [System.StringComparison]::OrdinalIgnoreCase) -or $rootPath.StartsWith($allowedBase + '\', [System.StringComparison]::OrdinalIgnoreCase))) {
    throw "Refusing to seed '$rootPath': the seed root must be inside $allowedBase."
}
New-Item -ItemType Directory -Force -Path $rootPath | Out-Null

# Backend/model paths: the existing development configuration when present,
# otherwise clearly synthetic paths. Never user text.
$server = 'C:\Stet-Verify\llama-server.exe'
$model = 'C:\Stet-Verify\synthetic-model.gguf'
$devSettings = Join-Path $workspace '.runtime/p3-desktop/settings.json'
if (Test-Path -LiteralPath $devSettings) {
    try {
        $dev = Get-Content -LiteralPath $devSettings -Raw | ConvertFrom-Json
        if ($dev.server) { $server = [string]$dev.server }
        if ($dev.model) { $model = [string]$dev.model }
    } catch {
        Write-Warning "[seed] dev settings.json unreadable; using synthetic paths: $($_.Exception.Message)"
    }
}
$serverAvailable = Test-Path -LiteralPath $server
$modelAvailable = Test-Path -LiteralPath $model

$config = [ordered]@{
    schema  = 1
    general = [ordered]@{
        show_welcome      = [bool]$ShowWelcome
        startup_requested = $false
    }
    backend = [ordered]@{
        executable = [ordered]@{ path = $server; unavailable = (-not $serverAvailable) }
    }
    models  = [ordered]@{
        correction      = [ordered]@{ path = $model; unavailable = (-not $modelAvailable) }
        chat            = [ordered]@{ path = $null; unavailable = $true }
        shared_hardware = [ordered]@{ context_size = 8192; gpu_layers = $null; flash_attn = $false }
        recents         = @()
    }
    inference = [ordered]@{}
    writing   = [ordered]@{
        default_strength        = 'full'
        default_template        = $null
        additional_instructions = 'Synthetic verification instruction: keep the author voice and the exact facts.'
        protected_terms         = @('Stet', 'synthetic-term')
        sampling                = [ordered]@{ temperature = 0.0; top_k = 1; top_p = 1.0; min_p = 0.0 }
        tasks                   = @()
        templates               = @()
    }
    chat      = [ordered]@{
        session_mode = 'conversation'
        sampling     = [ordered]@{ temperature = 0.0; top_k = 1; top_p = 1.0; min_p = 0.0 }
    }
    shortcuts = [ordered]@{
        bindings = @(
            [ordered]@{ id = 'review'; binding = 'F9'; mode = 'panel'; task = 'full' },
            [ordered]@{ id = 'silent'; binding = 'F10'; mode = 'silent'; task = 'spelling' },
            [ordered]@{ id = 'rewrite'; binding = 'Shift+F9'; mode = 'panel'; task = 'rewrite' }
        )
    }
    history = [ordered]@{ requested_enabled = (-not $HistoryOff); limit = 200 }
    migration = [ordered]@{}
}
$configPath = Join-Path $rootPath 'config.v2.json'
$config | ConvertTo-Json -Depth 8 | Set-Content -LiteralPath $configPath -Encoding utf8

# Synthetic records in the stet-store history journal format: a quarantine
# header, the consent provenance header, then one JSON object per record.
# Consent lives in the journal's provenance header (stet-store history format),
# and that is what the host reports as history.enabled. A fresh-profile root
# therefore gets a DISABLED provenance header and no records -- flipping only
# config.history.requested_enabled would leave a consented journal behind.
$journalEnabled = (-not $HistoryOff)
$records = @(
    [ordered]@{
        schema = 1; id = 'verify-0001'; timestamp = 1792250000; task_id = 'full'
        delivery = 'verified'; original = 'teh synthetic draft recieved teh batch today.'
        corrected = 'The synthetic draft received the batch today.'
        target_app = 'Verification Fixture'; undone = $false; imported = $false
    },
    [ordered]@{
        schema = 1; id = 'verify-0002'; timestamp = 1792249000; task_id = 'rewrite'
        delivery = 'copied'; original = 'we should maybe sort of check the synthetic numbers'
        corrected = 'We should check the synthetic numbers.'
        target_app = 'Verification Fixture'; undone = $false; imported = $false
    },
    [ordered]@{
        schema = 1; id = 'verify-0003'; timestamp = 1792248000; task_id = 'spelling'
        delivery = 'uncertain'; original = 'teh synthetic form has three misspeled words'
        corrected = 'The synthetic form has three misspelled words.'
        target_app = 'Verification Fixture'; undone = $true; imported = $false
    }
)
$journalLines = New-Object System.Collections.Generic.List[string]
$journalLines.Add('# quarantined {"count":0,"lines":[],"reasons":[]}')
$provenance = [ordered]@{ schema = 1; enabled = $journalEnabled; consent = $journalEnabled }
$journalLines.Add('# stet-history ' + ($provenance | ConvertTo-Json -Compress))
if ($journalEnabled) {
    foreach ($record in $records) {
        $journalLines.Add(($record | ConvertTo-Json -Compress -Depth 4))
    }
}
$journalPath = Join-Path $rootPath 'history.v2.jsonl'
$journalLines | Set-Content -LiteralPath $journalPath -Encoding utf8

[pscustomobject]@{
    root            = $rootPath
    config          = $configPath
    history         = $journalPath
    history_records = if ($journalEnabled) { $records.Count } else { 0 }
    history_journal_enabled = $journalEnabled
    show_welcome    = [bool]$ShowWelcome
    history_off     = [bool]$HistoryOff
    server          = $server
    server_exists   = $serverAvailable
    model           = $model
    model_exists    = $modelAvailable
} | ConvertTo-Json -Depth 4
