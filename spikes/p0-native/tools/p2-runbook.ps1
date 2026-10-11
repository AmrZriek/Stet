<#
.SYNOPSIS
    Print-only interactive runbook for owner-assisted Package 2 probe scenarios (B1-B8).

.DESCRIPTION
    Outputs precise step-by-step instructions for testing the owner-assisted cases
    documented in docs/P2-SCOPE.md §11 (Notepad, Edge, Electron fixture, IME composition,
    elevated target, external user copy, held modifiers, and focus lost mid-transaction).
    
    This script is print-only: it NEVER starts processes, NEVER touches the clipboard,
    and NEVER sends synthetic input.

.PARAMETER Case
    The case identifier to display: B1, B2, B3, B4, B5, B6, B7, B8, or all (default).

.EXAMPLE
    .\p2-runbook.ps1 -Case B1
    .\p2-runbook.ps1 -Case all
#>
#Requires -Version 5.1
[CmdletBinding()]
param(
    [ValidateSet("B1", "B2", "B3", "B4", "B5", "B6", "B7", "B8", "all")]
    [string]$Case = "all"
)

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

function Show-Header {
    Write-Host "================================================================================" -ForegroundColor Cyan
    Write-Host " STET PACKAGE 2 — OWNER-ASSISTED RUNBOOK (CASES B1 - B8)" -ForegroundColor Cyan
    Write-Host "================================================================================" -ForegroundColor Cyan
    Write-Host "PREREQUISITES AND SAFETY RULES:" -ForegroundColor Yellow
    Write-Host "  * Cases B7 and B8 exist because their automated arms record 'unverified' by design"
    Write-Host "    (a physical held key and a real foreground switch cannot be synthesised honestly)."
    Write-Host "  * Scenario A9 (focus-lost) is the same condition in fixture form and is"
    Write-Host "    B8's automated sibling: the probe's one documented SetForegroundWindow restore"
    Write-Host "    succeeded in the last recorded trial, so A9 remains"
    Write-Host "    unverified(focus_lost-restore-succeeded); do not force or relabel a refusal."
    Write-Host "================================================================================"
    Write-Host " FIRST CASE (B1) - THE ONLY THING NEEDED TO START"
    Write-Host "   1. Leave the 'listen' console running."
    Write-Host "   2. Open the editor, select the text, and CLICK INSIDE IT so that the editor is the"
    Write-Host "      foreground window - pressing F9 while your terminal is in front is refused on"
    Write-Host "      purpose (refused(terminal)), which is the console guard working."
    Write-Host "   3. Release every key, then press F9 once."
    Write-Host "   4. Paste back the single line the listen console printed."
    Write-Host "   Reading a listen line: 'act-N <binding> <outcome> verdict=<v> evidence=<dir>'."
    Write-Host "     verified ... verdict=pass         the edit was made and read back"
    Write-Host "     refused(x)/cancelled(x)/uncertain(x) verdict=unverified   record the exact outcome"
    Write-Host "     anything else, or verdict=fail     report it as-is: that is a defect"
    Write-Host "================================================================================"
    Write-Host "  1. Close only listen sessions you launched (Ctrl+C). Build changed binaries from spikes\p0-native:"
    Write-Host "       cargo build --offline --locked -p stet-p0-native-host -p stet-p0-native-uia"
    Write-Host "     Confirm target\debug\stet-p0-native.exe and stet-p0-native-uia.exe are newer"
    Write-Host "     than their changed sources; cargo test does not refresh the runnable binaries."
    Write-Host "     From the repo root, start the probe with explicit live acknowledgement:"
    Write-Host "       spikes\p0-native\target\debug\stet-p0-native.exe listen --live --max-activations 8 --seconds 120 --evidence-dir spikes\p0-native\evidence"
    Write-Host "     The console prints the hotkey registration status, then one line per activation like:"
    Write-Host "       act-3 F9 verified(...) verdict=pass"
    Write-Host "     with evidence written under:"
    Write-Host "       spikes\p0-native\evidence\p2-<stamp>-listen\act-<n>\"
    Write-Host "     The listener stops at its bound; Ctrl+C can stop your owned session sooner."
    Write-Host "     Note: 'listen' is the only command that reacts to real key presses, so it must be"
    Write-Host "     running before any B case is attempted."
    Write-Host "  2. Fixtures ONLY: Never test against personal or production documents."
    Write-Host "       - Notepad fixture:  spikes\p0-native\fixtures\notepad-scratch.txt"
    Write-Host "       - Browser/Electron: dedicated workspace profiles and launch commands in"
    Write-Host "         docs\CODEX-COMPUTER-USE-HANDOFF.md; never use a personal/logged-in profile."
    Write-Host "  3. B4 requires a real composing IME with visible composition/candidate state."
    Write-Host "     An Arabic keyboard layout or Arabic text alone does not establish composition."
    Write-Host "  4. B5 requires separate authorization for an elevated launch (UAC prompt), while the"
    Write-Host "     listen session itself MUST be started from a normal, non-elevated console."
    Write-Host "     B6/new clipboard-copy setup also needs separate permission; never clear or seed"
    Write-Host "     the interactive clipboard, run-all, or desktop A15-A20 to make a trial pass."
    Write-Host "  5. This runbook is PRINT-ONLY. It will not launch processes or modify any state."
    Write-Host "================================================================================`n" -ForegroundColor Cyan
}

function Show-B1 {
    Write-Host "--------------------------------------------------------------------------------" -ForegroundColor White
    Write-Host " CASE B1: Notepad + notepad-scratch.txt Selection (Win32 RichEdit / Edit Control)" -ForegroundColor Green
    Write-Host "--------------------------------------------------------------------------------" -ForegroundColor White
    Write-Host "Goal:"
    Write-Host "  Verify selection capture and in-place uppercase injection on a classic native editor."
    Write-Host ""
    Write-Host "Instructions:"
    Write-Host "  1. Open Notepad with the scratch fixture:"
    Write-Host "       notepad.exe spikes\p0-native\fixtures\notepad-scratch.txt"
    Write-Host "  2. In Notepad, use the mouse or keyboard (Shift+Arrows) to select the phrase:"
    Write-Host "       'hello world from notepad scratch'"
    Write-Host "  3. With the 'listen' session from prerequisite 1 running, press the hotkey: [F9]"
    Write-Host ""
    Write-Host "Expected Result to Report Back:"
    Write-Host "  - The selected text transforms in place to uppercase:"
    Write-Host "       'HELLO WORLD FROM NOTEPAD SCRATCH'"
    Write-Host "  - Report back the printed activation line verbatim (act number, binding, observed outcome, verdict):"
    Write-Host "       e.g. 'act-1 F9 verified(...) verdict=pass'"
    Write-Host "  - The approved paste path temporarily publishes text. Check clipboard.jsonl for"
    Write-Host "    restored, restore_skipped(newer_copy), deferred or failed settlement separately."
    Write-Host "    A restored snapshot preserves representations; it does not preserve its old sequence."
    Write-Host "  - In case of refusal or failure, report the activation line and summary.json verdict."
}

function Show-B2 {
    Write-Host "--------------------------------------------------------------------------------" -ForegroundColor White
    Write-Host " CASE B2: Edge / Web Browser + browser-scratch.html Selection (Chromium UIA)" -ForegroundColor Green
    Write-Host "--------------------------------------------------------------------------------" -ForegroundColor White
    Write-Host "Goal:"
    Write-Host "  Verify selection capture across both <textarea> and contenteditable elements in Chromium."
    Write-Host ""
    Write-Host "Instructions:"
    Write-Host "  1. Launch Microsoft Edge with the scratch HTML fixture:"
    Write-Host "       Use the dedicated-profile Edge launch in docs\CODEX-COMPUTER-USE-HANDOFF.md."
    Write-Host "  2. Part A (<textarea>):"
    Write-Host "       - Click inside the <textarea id=""ta"">."
    Write-Host "       - Select the ASCII text: 'hello world plain ascii text for single-range selection'."
    Write-Host "       - With the 'listen' session running, press: [F9]"
    Write-Host "  3. Part B (contenteditable):"
    Write-Host "       - Click inside the <div id=""ce"" contenteditable=""true"">."
    Write-Host "       - Select: 'Single-range selection target paragraph for verify readback testing.'"
    Write-Host "       - With the 'listen' session running, press: [F9]"
    Write-Host ""
    Write-Host "Expected Result to Report Back:"
    Write-Host "  - For both controls, the selected text transforms in place to uppercase."
    Write-Host "  - Report back the printed activation lines verbatim (act number, binding, observed outcome, verdict) for both controls."
    Write-Host "  - Surrounding Arabic text ('مرحبا بالعالم') remains completely intact."
    Write-Host "  - Report back whether Edge UIA required focus restoration or special handling."
    Write-Host ""
}

function Show-B3 {
    Write-Host "--------------------------------------------------------------------------------" -ForegroundColor White
    Write-Host " CASE B3: Electron Fixture Selection (<textarea> and contenteditable)" -ForegroundColor Green
    Write-Host "--------------------------------------------------------------------------------" -ForegroundColor White
    Write-Host "Goal:"
    Write-Host "  Verify selection capture and injection in an Electron desktop application."
    Write-Host ""
    Write-Host "Instructions:"
    Write-Host "  1. Launch the disposable Electron test fixture:"
    Write-Host "       Use the existing Electron binary and dedicated workspace profile launch in"
    Write-Host "       docs\CODEX-COMPUTER-USE-HANDOFF.md; no dependency installation is needed."
    Write-Host "  2. In the Electron window:"
    Write-Host "       - Select the text: 'line three stays put' in the textarea."
    Write-Host "       - With the 'listen' session running, press: [F9]"
    Write-Host "       - In the contenteditable region, select: 'Second paragraph of placeholder text.'"
    Write-Host "       - With the 'listen' session running, press: [F9]"
    Write-Host ""
    Write-Host "Expected Result to Report Back:"
    Write-Host "  - Both selections transform to uppercase in place ('LINE THREE STAYS PUT')."
    Write-Host "  - Report back the printed activation line verbatim for each activation (act number, binding, outcome, verdict)."
    Write-Host "  - Report any discrepancy in focus epoch or UIA element runtime IDs."
    Write-Host ""
}

function Show-B4 {
    Write-Host "--------------------------------------------------------------------------------" -ForegroundColor White
    Write-Host " CASE B4: IME Composition in Target (Trigger Mid-Composition)" -ForegroundColor Green
    Write-Host "--------------------------------------------------------------------------------" -ForegroundColor White
    Write-Host "Goal:"
    Write-Host "  Observe probe behavior when a transaction is triggered while an IME composition is active."
    Write-Host ""
    Write-Host "Instructions:"
    Write-Host "  1. Use an already-installed composing IME (e.g. Japanese/Chinese), with explicit"
    Write-Host "     permission for this manual trial; do not install or change OS configuration."
    Write-Host "  2. Focus an editable field (such as Notepad or the Electron fixture)."
    Write-Host "  3. Begin composing characters so the active composition underline / candidate window is visible."
    Write-Host "  4. DO NOT commit or press Enter."
    Write-Host "  5. With the 'listen' session running, press the trigger hotkey: [F9]"
    Write-Host ""
    Write-Host "Expected Result to Report Back:"
    Write-Host "  - Safe refusal or documented terminal outcome:"
    Write-Host "       e.g., 'refused(known_empty)' or 'refused(ambiguous)'."
    Write-Host "  - CRITICAL: NO partial keystroke injection and NO corrupted composition text."
    Write-Host "  - Report back the printed activation line verbatim (act number, binding, observed outcome, verdict)."
    Write-Host "  - Report the exact observed state: does the IME commit, cancel, or stay open?"
    Write-Host ""
}

function Show-B5 {
    Write-Host "--------------------------------------------------------------------------------" -ForegroundColor White
    Write-Host " CASE B5: Elevated Target (Process Integrity Higher Than Probe)" -ForegroundColor Green
    Write-Host "--------------------------------------------------------------------------------" -ForegroundColor White
    Write-Host "Goal:"
    Write-Host "  Verify that targeting an elevated process from a medium-integrity probe safely refuses."
    Write-Host ""
    Write-Host "Instructions:"
    Write-Host "  1. Ensure the 'listen' probe session was started from a NORMAL (non-elevated) console (Medium Integrity)."
    Write-Host "  2. After separate authorization, launch elevated Notepad (will prompt UAC):"
    Write-Host "       Start-Process notepad.exe -ArgumentList ""spikes\p0-native\fixtures\notepad-scratch.txt"" -Verb RunAs"
    Write-Host "  3. In the elevated Notepad, select text: 'Single-range selection target line'."
    Write-Host "  4. With the non-elevated 'listen' session running, press the hotkey: [F9]"
    Write-Host ""
    Write-Host "Expected Result to Report Back:"
    Write-Host "  - The probe MUST refuse the operation without attempting injection."
    Write-Host "  - Outcome must record: 'refused(elevated)'."
    Write-Host "  - Report back the printed activation line verbatim (act number, binding, observed outcome, verdict)."
    Write-Host "  - No keystrokes are sent to the elevated window; document remains unchanged."
    Write-Host ""
}

function Show-B6 {
    Write-Host "--------------------------------------------------------------------------------" -ForegroundColor White
    Write-Host " CASE B6: External User Copy During Active Transaction (Race Detection)" -ForegroundColor Green
    Write-Host "--------------------------------------------------------------------------------" -ForegroundColor White
    Write-Host "Goal:"
    Write-Host "  Verify clipboard safety: if the user copies text during an active clipboard transaction,"
    Write-Host "  the newer copy is preserved and NOT overwritten by the probe's restore."
    Write-Host ""
    Write-Host "Instructions:"
    Write-Host "  1. Obtain permission for copying scratch text: Ctrl+C replaces the current clipboard."
    Write-Host "     Prepare two owned scratch controls/windows, with known source text selected in the second."
    Write-Host "     Trigger ordinary F9 on the first target; no capture fallback or staged provider is wired here."
    Write-Host "  2. While that transaction is active, copy the selection from the second owned scratch window."
    Write-Host "     Preserve timing/stage evidence; a copy outside the transaction does not prove this race."
    Write-Host "  3. Allow the probe transaction to complete its restore phase."
    Write-Host ""
    Write-Host "Expected Result to Report Back:"
    Write-Host "  - Clipboard sequence number change is detected by the probe."
    Write-Host "  - Outcome in clipboard.jsonl records: 'restore_skipped(newer_copy)'."
    Write-Host "  - Only an owned scratch destination may be used to inspect the authorized newer copy."
    Write-Host "  - Probe never clobbers newer clipboard data."
    Write-Host "  - Report back the printed activation line verbatim from the 'listen' console."
    Write-Host ""
}
function Show-B7 {
    Write-Host "--------------------------------------------------------------------------------" -ForegroundColor White
    Write-Host " CASE B7: Held Modifiers (Physical Key-Release Timeout)" -ForegroundColor Green
    Write-Host "--------------------------------------------------------------------------------" -ForegroundColor White
    Write-Host "Goal:"
    Write-Host "  Verify that holding modifier keys (Shift, Ctrl, or Alt) during a trigger safely aborts"
    Write-Host "  the transaction without partial keystroke injection."
    Write-Host ""
    Write-Host "Instructions:"
    Write-Host "  1. Ensure the 'listen' probe session from prerequisite 1 is running in its console."
    Write-Host "  2. Open a scratch fixture (e.g. Notepad with fixtures\notepad-scratch.txt)."
    Write-Host "  3. Select any text (e.g. 'hello world from notepad scratch')."
    Write-Host "  4. Trigger-release subcase: press physical F9 and keep F9 itself down for at least"
    Write-Host "     600 ms, then release. MOD_NOREPEAT prevents held-trigger replay."
    Write-Host "  5. Modifier subcase: trigger F9 with no modifiers, then immediately hold Shift/Ctrl/Alt"
    Write-Host "     through the release/final check. Record whether the held state was actually observed."
    Write-Host "     Shift+F9 is Repeat: before a verified original it refuses stale_original;"
    Write-Host "     Ctrl/Alt+F9 may not match a registered binding. Those do not prove keys_held."
    Write-Host ""
    Write-Host "Expected Result to Report Back:"
    Write-Host "  - The transaction aborts with: 'refused(keys_held)'."
    Write-Host "  - NO characters are inserted; the document text is completely unchanged."
    Write-Host "  - Record the keys observed at activation and the check refusal in events.jsonl."
    Write-Host "    A missed timing window remains unverified; GUI-tool chords do not prove physical holding."
    Write-Host "  - Report back the printed activation line verbatim (act number, binding, observed outcome, verdict) and confirm document remains untouched."
}

function Show-B8 {
    Write-Host "--------------------------------------------------------------------------------" -ForegroundColor White
    Write-Host " CASE B8: Focus Lost Mid-Transaction (Foreground Switched Before Injection)" -ForegroundColor Green
    Write-Host "--------------------------------------------------------------------------------" -ForegroundColor White
    Write-Host "Goal:"
    Write-Host "  Verify that switching foreground focus away from the target before injection safely refuses"
    Write-Host "  the transaction and preserves document integrity."
    Write-Host ""
    Write-Host "Instructions:"
    Write-Host "  1. Have a scratch document open with an active text selection."
    Write-Host "  2. Have a second owned scratch window/control visible beside it; do not target owner windows."
    Write-Host "  3. With the 'listen' session running, trigger capture with [F9] and immediately press [Alt+Tab] or click the other window,"
    Write-Host "     so that foreground focus leaves the captured window before injection occurs."
    Write-Host ""
    Write-Host "Expected Result to Report Back:"
    Write-Host "  - The transaction refuses with: 'refused(focus_lost)' or 'refused(target_mismatch)'."
    Write-Host "  - NO text is inserted into either window; both documents remain unchanged."
    Write-Host "  - Focus epoch change or foreground mismatch is recorded in the evidence logs."
    Write-Host "  - Report back the printed activation line verbatim (act number, binding, observed outcome, verdict) and confirm documents are unchanged."
    Write-Host "  - This case is the owner-run form of automated scenario A9; a passing A9 in"
    Write-Host "    the automated arm would require the missing observation, and it says so"
    Write-Host "    with unverified(focus_lost-restore-succeeded) rather than forcing a pass."
    Write-Host ""
}


Show-Header

switch ($Case) {
    "B1" { Show-B1 }
    "B2" { Show-B2 }
    "B3" { Show-B3 }
    "B4" { Show-B4 }
    "B5" { Show-B5 }
    "B6" { Show-B6 }
    "B7" { Show-B7 }
    "B8" { Show-B8 }
    "all" {
        Show-B1
        Show-B2
        Show-B3
        Show-B4
        Show-B5
        Show-B6
        Show-B7
        Show-B8
    }
}
