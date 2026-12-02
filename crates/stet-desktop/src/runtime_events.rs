//! Bounded operational evidence. Only codes, numeric facts and a binary digest
//! enter this log; correction content remains a separate opt-in facility.
use crate::shortcuts::BindingStatus;
use sha2::{Digest, Sha256};
use std::{
    io::Read,
    path::Path,
    sync::{Arc, Mutex},
    time::{Duration, SystemTime, UNIX_EPOCH},
};
use stet_v2_core::{correction::CorrectionError, protection::ProtectionError};
use stet_v2_engine::EngineError;
use stet_v2_store::diagnostics::{AppendOutcome, RoutineLog, RoutineOutcome, RoutineRecord};

#[derive(Clone)]
pub struct RuntimeEvents(Arc<Mutex<RoutineLog>>);

impl RuntimeEvents {
    pub fn new(root: &Path) -> Self {
        Self(Arc::new(Mutex::new(
            RoutineLog::new(root.join("logs")).expect("the static routine document is valid"),
        )))
    }

    pub fn record(
        &self,
        event: &str,
        outcome: RoutineOutcome,
        reason: Option<&str>,
        elapsed: Duration,
    ) -> Result<(), String> {
        let record = Self::record_value(event, outcome, reason, elapsed)?;
        let log = self
            .0
            .lock()
            .map_err(|_| "Routine logging stopped after a worker failure.")?;
        Self::append(&log, &record)
    }

    fn record_value(
        event: &str,
        outcome: RoutineOutcome,
        reason: Option<&str>,
        elapsed: Duration,
    ) -> Result<RoutineRecord, String> {
        let timestamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_millis()
            .min(u64::MAX as u128) as u64;
        let mut record = RoutineRecord::new(event, outcome)
            .map_err(|e| e.to_string())?
            .count("pid", u64::from(std::process::id()))
            .map_err(|e| e.to_string())?
            .count("unix_ms", timestamp)
            .map_err(|e| e.to_string())?
            .duration_ms("elapsed", elapsed.as_millis().min(u64::MAX as u128) as u64)
            .map_err(|e| e.to_string())?;
        if let Some(reason) = reason {
            record = record.reason(reason).map_err(|e| e.to_string())?;
        }
        Ok(record)
    }

    fn append(log: &RoutineLog, record: &RoutineRecord) -> Result<(), String> {
        match log.record(record).map_err(|e| e.to_string())? {
            AppendOutcome::Written { .. } => Ok(()),
            AppendOutcome::Full { reason } => Err(reason),
            AppendOutcome::RecordTooLarge { .. } => {
                Err("Routine event exceeded the storage limit.".into())
            }
        }
    }

    /// Keep delivery diagnostics useful without retaining text, window ids, or app names.
    pub fn record_delivery(&self, outcome: &str, checks: &serde_json::Value) -> Result<(), String> {
        // `uncertain(...)` is a real verdict, not an unknown one. Flatten the
        // parenthesis form into the flat reason vocabulary so the recorded
        // code keeps which uncertainty it was (no receipt, mismatch,
        // unavailable) instead of collapsing every one into `unknown_delivery`.
        let code = if let Some(rest) = outcome.strip_prefix("refused(") {
            rest.split_once(')').map_or(rest, |(inner, _)| inner)
        } else if let Some(rest) = outcome.strip_prefix("sidecar ") {
            if rest.starts_with('`') && rest.contains(" exceeded its ") {
                "sidecar_timeout"
            } else if rest.starts_with("unresponsive") {
                "hung_broker"
            } else {
                "helper_unavailable"
            }
        } else {
            outcome
        };
        let flat: String = code
            .chars()
            .map(|character| match character {
                '(' | ')' | '.' | '-' => '_',
                other => other,
            })
            .collect();
        let flat = flat.trim_matches('_');
        let code = if !flat.is_empty()
            && flat.len() <= 64
            && flat
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
        {
            flat
        } else {
            "unknown_delivery"
        };
        let mut record = Self::record_value(
            "replacement_finished",
            if outcome == "verified" {
                RoutineOutcome::Completed
            } else {
                RoutineOutcome::Failed
            },
            Some(code),
            Duration::ZERO,
        )?;
        for key in [
            "window_exists",
            "process_alive",
            "process_lifetime_matches",
            "foreground_window_matches",
            "foreground_process_matches",
            "control_signature_matches",
            "runtime_identity_matches",
            "selection_range_matches",
            "selected_text_matches",
            "document_matches",
            "focused_runtime_identity_matches",
            "focused_control_signature_matches",
            "window_stable",
            "admitted_on_window_only",
            "readback_seen_document",
            "readback_prefix_matched",
            "readback_suffix_matched",
            "readback_middle_matched",
            "readback_doc_changed_from_original",
        ] {
            if let Some(value) = checks[key].as_bool() {
                record = record
                    .count(key, u64::from(value))
                    .map_err(|e| e.to_string())?;
            }
        }
        if let Some(units) = checks["readback_observed_units"].as_u64() {
            record = record
                .count("readback_observed_units", units)
                .map_err(|e| e.to_string())?;
        }
        if let Some(format) = checks["clipboard_format_id"].as_u64() {
            record = record
                .count("clipboard_format_id", format)
                .map_err(|e| e.to_string())?;
        }
        let log = self
            .0
            .lock()
            .map_err(|_| "Routine logging stopped after a worker failure.")?;
        Self::append(&log, &record)
    }

    /// Record hardware placement and memory placement without retaining paths or text.
    pub fn record_model_hardware(
        &self,
        event: &str,
        outcome: RoutineOutcome,
        observation: &serde_json::Value,
    ) -> Result<(), String> {
        let placement = observation["placement"]
            .as_str()
            .filter(|value| matches!(*value, "gpu" | "hybrid" | "cpu" | "unknown"));
        let mut record = Self::record_value(event, outcome, placement, Duration::ZERO)?;
        for key in ["layers_on_gpu", "total_layers"] {
            if let Some(value) = observation[key].as_u64() {
                record = record.count(key, value).map_err(|e| e.to_string())?;
            }
        }
        if let Some(cpu_bytes) = observation["cpu_model_bytes"].as_u64() {
            record = record
                .count("cpu_mib", (cpu_bytes + 524_288) / 1_048_576)
                .map_err(|e| e.to_string())?;
        }
        if let Some(gpu_bytes) = observation["gpu_model_bytes"].as_u64() {
            record = record
                .count("gpu_mib", (gpu_bytes + 524_288) / 1_048_576)
                .map_err(|e| e.to_string())?;
        }
        if let Some(fell_back) = observation["fell_back_to_cpu"].as_bool() {
            record = record
                .count("fell_back_to_cpu", u64::from(fell_back))
                .map_err(|e| e.to_string())?;
        }
        if let Some(live_gpu) = observation["live_gpu_active"].as_bool() {
            record = record
                .count("live_gpu_active", u64::from(live_gpu))
                .map_err(|e| e.to_string())?;
        }
        let log = self
            .0
            .lock()
            .map_err(|_| "Routine logging stopped after a worker failure.")?;
        Self::append(&log, &record)
    }

    pub fn record_action_refusal(
        &self,
        event: &str,
        action: &str,
        code: &str,
        job: u64,
        revision: u64,
        operation: u64,
    ) -> Result<(), String> {
        let outcome = if event == "request_refused" {
            RoutineOutcome::Refused
        } else {
            RoutineOutcome::Failed
        };
        let record = Self::record_value(event, outcome, Some(code), Duration::ZERO)?
            .count(action, 1)
            .map_err(|e| e.to_string())?
            .count("job", job)
            .map_err(|e| e.to_string())?
            .count("revision", revision)
            .map_err(|e| e.to_string())?
            .count("operation", operation)
            .map_err(|e| e.to_string())?;
        let log = self
            .0
            .lock()
            .map_err(|_| "Routine logging stopped after a worker failure.")?;
        Self::append(&log, &record)
    }

    /// A native capture refusal: the code as the reason plus the numeric UIA facts that are
    /// too noisy for the panel but decide the diagnosis.
    pub fn record_capture_refusal(
        &self,
        code: &str,
        control_type: Option<u64>,
        hresult: Option<u32>,
        stage: Option<&str>,
    ) -> Result<(), String> {
        let mut record = Self::record_value(
            "capture_refused",
            RoutineOutcome::Failed,
            Some(code),
            Duration::ZERO,
        )?;
        if let Some(control_type) = control_type {
            record = record
                .count("uia_control_type", control_type)
                .map_err(|e| e.to_string())?;
        }
        if let Some(hresult) = hresult {
            record = record
                .count("hresult", u64::from(hresult))
                .map_err(|e| e.to_string())?;
        }
        if let Some(stage) = stage.filter(|stage| {
            !stage.is_empty()
                && stage.len() <= 48
                && stage
                    .bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
        }) {
            record = record
                .count(&format!("stage_{stage}"), 1)
                .map_err(|e| e.to_string())?;
        }
        let log = self
            .0
            .lock()
            .map_err(|_| "Routine logging stopped after a worker failure.")?;
        Self::append(&log, &record)
    }

    pub fn record_build(&self) -> Result<(), String> {
        let mut file = std::fs::File::open(
            std::env::current_exe().map_err(|_| "Build identity unavailable.")?,
        )
        .map_err(|_| "Build identity unavailable.")?;
        let mut digest = Sha256::new();
        let mut buffer = [0_u8; 65536];
        loop {
            let read = file
                .read(&mut buffer)
                .map_err(|_| "Build identity unavailable.")?;
            if read == 0 {
                break;
            }
            digest.update(&buffer[..read]);
        }
        self.record(
            "build_identity",
            RoutineOutcome::Completed,
            Some(&format!("{:x}", digest.finalize())),
            Duration::ZERO,
        )
    }

    pub fn export_redacted(&self) -> Result<String, String> {
        let lines = self
            .0
            .lock()
            .map_err(|_| "Routine diagnostics unavailable.")?
            .read_lines()
            .map_err(|e| e.to_string())?;
        let mut output = String::from("\nRoutine events (content-free; retained sessions):\n");
        for line in lines {
            output.push_str(&stet_v2_store::diagnostics::redact_line(&line.text));
            output.push('\n');
        }
        Ok(output)
    }

    /// A panic hook must not block on a lock held by the panicking thread and
    /// must never format the panic payload (it may contain selected text).
    pub fn record_panic(&self, file: &str, line: u32) {
        let location = sanitize_panic_location(file, line);
        if let Ok(log) = self.0.try_lock()
            && let Ok(record) = Self::record_value(
                "process_panic",
                RoutineOutcome::Failed,
                Some(&location),
                Duration::ZERO,
            )
            && let Ok(record) = record.count("source_line", u64::from(line))
        {
            let _ = Self::append(&log, &record);
        }
    }

    /// Record global hotkey registration health and conflicted binding IDs (no user text).
    pub fn record_hotkey_status(
        &self,
        event: &str,
        statuses: &[BindingStatus],
    ) -> Result<(), String> {
        let configured = statuses.len() as u64;
        let conflicts: Vec<String> = statuses
            .iter()
            .filter(|status| status.conflict.is_some())
            .map(|status| sanitize_code_fragment(&status.id))
            .filter(|id| !id.is_empty())
            .collect();
        let conflict_count = statuses
            .iter()
            .filter(|status| status.conflict.is_some())
            .count() as u64;
        let active = configured.saturating_sub(conflict_count);
        let reason = if conflict_count == 0 {
            "all_registered".to_owned()
        } else if conflicts.is_empty() {
            "conflict".to_owned()
        } else {
            let mut joined = format!("conflict_{}", conflicts.join("_"));
            joined.truncate(64);
            joined
        };
        let record = Self::record_value(
            event,
            if conflict_count == 0 {
                RoutineOutcome::Completed
            } else {
                RoutineOutcome::Failed
            },
            Some(&reason),
            Duration::ZERO,
        )?
        .count("configured", configured)
        .map_err(|e| e.to_string())?
        .count("active", active)
        .map_err(|e| e.to_string())?
        .count("conflicts", conflict_count)
        .map_err(|e| e.to_string())?;
        let log = self
            .0
            .lock()
            .map_err(|_| "Routine logging stopped after a worker failure.")?;
        Self::append(&log, &record)
    }

    /// Record whether capture succeeded via UIA or clipboard fallback.
    pub fn record_capture_completed(&self, method: &str) -> Result<(), String> {
        let code = sanitize_code_fragment(method);
        let reason = if code.is_empty() {
            "unknown"
        } else {
            code.as_str()
        };
        self.record(
            "capture_completed",
            RoutineOutcome::Completed,
            Some(reason),
            Duration::ZERO,
        )
    }

    /// Record content-free correction streaming and chunk regression telemetry.
    pub fn record_correction_telemetry(
        &self,
        ttff_ms: u64,
        preview_frames: u64,
        noop_chunks: u64,
        fallback_resets: u64,
        elapsed: Duration,
    ) -> Result<(), String> {
        let record = Self::record_value(
            "correction_telemetry",
            RoutineOutcome::Completed,
            None,
            elapsed,
        )?
        .count("ttff_ms", ttff_ms)
        .map_err(|e| e.to_string())?
        .count("preview_frames", preview_frames)
        .map_err(|e| e.to_string())?
        .count("noop_chunks", noop_chunks)
        .map_err(|e| e.to_string())?
        .count("fallback_resets", fallback_resets)
        .map_err(|e| e.to_string())?;
        let log = self
            .0
            .lock()
            .map_err(|_| "Routine logging stopped after a worker failure.")?;
        Self::append(&log, &record)
    }
}

fn sanitize_code_fragment(input: &str) -> String {
    let mut out: String = input
        .chars()
        .map(|c| {
            let lower = c.to_ascii_lowercase();
            if lower.is_ascii_lowercase()
                || lower.is_ascii_digit()
                || matches!(lower, '.' | '-' | '_')
            {
                lower
            } else {
                '_'
            }
        })
        .collect();
    if out.len() > 64 {
        out.truncate(64);
    }
    out
}

pub fn sanitize_panic_location(file: &str, line: u32) -> String {
    let raw_segments: Vec<&str> = file
        .split(['/', '\\'])
        .filter(|seg| !seg.is_empty())
        .collect();
    let (segments, under_users) = if let Some(pos) = raw_segments
        .iter()
        .position(|seg| seg.eq_ignore_ascii_case("users"))
        && !raw_segments[..pos]
            .iter()
            .any(|seg| *seg == "crates" || *seg == "src")
    {
        // Strip Windows `Users\<account>` prefixes before checking `crates`/`src`
        // so paths like `C:\Users\SecretAccount\src\main.rs` never retain `<account>`.
        (&raw_segments[(pos + 2).min(raw_segments.len())..], true)
    } else {
        (raw_segments.as_slice(), false)
    };
    let tail_start = if let Some(pos) = segments.iter().rposition(|seg| *seg == "crates") {
        (pos + 1).min(segments.len())
    } else if let Some(pos) = segments.iter().rposition(|seg| *seg == "src") {
        pos.saturating_sub(1)
    } else if under_users {
        segments.len().saturating_sub(1)
    } else {
        segments.len().saturating_sub(2)
    };
    let joined = segments[tail_start..].join(".");
    let mut clean = sanitize_code_fragment(&joined);
    if clean.is_empty() {
        clean = "unknown".to_owned();
    }
    let suffix = format!("_{line}");
    let max_prefix = 64usize.saturating_sub(suffix.len());
    if clean.len() > max_prefix {
        let start = clean.len() - max_prefix;
        clean = clean[start..].to_owned();
    }
    format!("{clean}{suffix}")
}

pub fn engine_code(error: &EngineError) -> &'static str {
    match error {
        EngineError::Configuration => "configuration",
        EngineError::Spawn => "spawn",
        EngineError::Exited(_) => "server_exited",
        EngineError::UnsupportedArchitecture { .. } => "unsupported_model_architecture",
        EngineError::LoadingDeadline => "loading_deadline",
        EngineError::Cancelled => "cancelled",
        EngineError::ModelMetadata => "model_metadata",
        EngineError::TemplateMismatch => "template_mismatch",
        EngineError::UnsupportedTemplate => "unsupported_template",
        EngineError::UnsupportedHardware => "unsupported_hardware",
        EngineError::DeviceUnavailable => "device_unavailable",
        EngineError::HardwareConflict => "hardware_conflict",
        EngineError::ContextOverflow => "context_overflow",
        EngineError::Http => "http",
        EngineError::BackendStatus { .. } => "backend_status",
        EngineError::ResponseTooLarge => "response_too_large",
        EngineError::Protocol => "protocol",
        EngineError::Sampling(_) => "sampling",
        // The typed admission subtype is the one fact an after-the-fact diagnosis needs:
        // "admission" alone cannot separate a marker refusal from an incomplete stream.
        // These are fixed codes, so the routine log still carries no selected text.
        EngineError::Admission(error) => admission_code(error),
    }
}

pub fn protection_code(error: &ProtectionError) -> &'static str {
    match error {
        ProtectionError::EmptySelection => "admission_empty_selection",
        ProtectionError::TooLarge => "admission_too_large",
        ProtectionError::InvalidSpan => "admission_invalid_span",
        ProtectionError::InvalidTerms => "admission_invalid_terms",
        ProtectionError::MarkerMismatch => "admission_marker_mismatch",
        ProtectionError::LayoutMismatch => "admission_layout_mismatch",
        ProtectionError::SyntaxMismatch => "admission_syntax_mismatch",
        ProtectionError::EmptyOutput => "admission_empty_output",
        ProtectionError::AmbiguousEdit => "admission_ambiguous_edit",
        ProtectionError::UnsupportedSyntax => "admission_unsupported_syntax",
    }
}

pub fn admission_code(error: &CorrectionError) -> &'static str {
    match error {
        CorrectionError::StaleResult => "admission_stale_result",
        CorrectionError::IncompleteOutput => "admission_incomplete_output",
        CorrectionError::ProtocolFailure => "admission_protocol_failure",
        CorrectionError::Cancelled => "admission_cancelled",
        CorrectionError::AlreadyAttempted => "admission_already_attempted",
        CorrectionError::NotComplete => "admission_not_complete",
        CorrectionError::OutputLengthAnomaly => "admission_output_length_anomaly",
        CorrectionError::Protection(error) => protection_code(error),
    }
}

#[cfg(test)]
mod admission_code_tests {
    use super::*;

    #[test]
    fn replacement_failures_record_the_failed_checks_without_content() {
        let root = std::env::temp_dir().join(format!(
            "stet-delivery-events-{}",
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&root).unwrap();
        let events = RuntimeEvents::new(&root);
        events
            .record_delivery(
                "refused(target_mismatch)",
                &serde_json::json!({
                    "foreground_window_matches":false, "runtime_identity_matches":true,
                    "selected_text":"private selected words"
                }),
            )
            .unwrap();
        let text = std::fs::read_to_string(root.join("logs/events.jsonl")).unwrap();
        let record: serde_json::Value = serde_json::from_str(text.trim()).unwrap();
        assert_eq!(record["event"], "replacement_finished");
        assert_eq!(record["outcome"], "failed");
        assert_eq!(record["reason"], "target_mismatch");
        assert_eq!(record["counts"]["foreground_window_matches"], 0);
        assert_eq!(record["counts"]["runtime_identity_matches"], 1);
        assert!(!text.contains("private selected words"));
        events
            .record_delivery(
                "refused(unsupported_clipboard_format)",
                &serde_json::json!({
                    "clipboard_format_id": 49152,
                    "clipboard_format_name": "private app format",
                }),
            )
            .unwrap();
        let text = std::fs::read_to_string(root.join("logs/events.jsonl")).unwrap();
        let row: serde_json::Value = serde_json::from_str(text.lines().last().unwrap()).unwrap();
        assert_eq!(row["reason"], "unsupported_clipboard_format");
        assert_eq!(row["counts"]["clipboard_format_id"], 49152);
        assert!(!text.contains("private app format"));
        // A parenthesized uncertainty keeps its own code in the log instead of
        // collapsing every unverified delivery into `unknown_delivery`.
        events
            .record_delivery("uncertain(no_receipt)", &serde_json::json!({}))
            .unwrap();
        let text = std::fs::read_to_string(root.join("logs/events.jsonl")).unwrap();
        let row: serde_json::Value = serde_json::from_str(text.lines().last().unwrap()).unwrap();
        assert_eq!(row["reason"], "uncertain_no_receipt");
    }

    #[test]
    fn every_admission_subtype_has_its_own_content_free_code() {
        let cases = [
            CorrectionError::StaleResult,
            CorrectionError::IncompleteOutput,
            CorrectionError::ProtocolFailure,
            CorrectionError::Cancelled,
            CorrectionError::AlreadyAttempted,
            CorrectionError::NotComplete,
            CorrectionError::OutputLengthAnomaly,
            CorrectionError::Protection(ProtectionError::EmptySelection),
            CorrectionError::Protection(ProtectionError::TooLarge),
            CorrectionError::Protection(ProtectionError::InvalidSpan),
            CorrectionError::Protection(ProtectionError::InvalidTerms),
            CorrectionError::Protection(ProtectionError::MarkerMismatch),
            CorrectionError::Protection(ProtectionError::LayoutMismatch),
            CorrectionError::Protection(ProtectionError::SyntaxMismatch),
            CorrectionError::Protection(ProtectionError::EmptyOutput),
            CorrectionError::Protection(ProtectionError::AmbiguousEdit),
            CorrectionError::Protection(ProtectionError::UnsupportedSyntax),
        ];
        let mut codes = std::collections::BTreeSet::new();
        for error in &cases {
            let code = admission_code(error);
            assert!(code.starts_with("admission_"), "{code}");
            assert!(
                codes.insert(code),
                "{code} must identify one subtype, not several"
            );
        }
        assert_eq!(codes.len(), cases.len());
        assert_eq!(
            admission_code(&CorrectionError::Protection(
                ProtectionError::LayoutMismatch
            )),
            "admission_layout_mismatch"
        );
        assert_eq!(
            admission_code(&CorrectionError::Protection(
                ProtectionError::SyntaxMismatch
            )),
            "admission_syntax_mismatch"
        );
    }

    #[test]
    fn panic_and_hotkey_events_keep_diagnostics_useful_and_content_free() {
        let root = std::env::temp_dir().join(format!(
            "stet-deep-logging-{}",
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&root).unwrap();
        let events = RuntimeEvents::new(&root);
        events.record_panic(
            r"C:\Users\SecretAccount\.cargo\registry\src\tao-0.30.0\src\platform_impl\windows\event_loop\runner.rs",
            371,
        );
        events.record_panic(r"C:\Users\SecretAccount\Desktop\private_note.rs", 42);
        events
            .record_hotkey_status(
                "hotkey_startup",
                &[
                    BindingStatus {
                        id: "review".into(),
                        binding: "F9".into(),
                        conflict: None,
                    },
                    BindingStatus {
                        id: "silent".into(),
                        binding: "F10".into(),
                        conflict: Some("Win32 error 1409".into()),
                    },
                ],
            )
            .unwrap();
        events
            .record_capture_completed("clipboard_capture")
            .unwrap();

        let text = std::fs::read_to_string(root.join("logs/events.jsonl")).unwrap();
        assert!(!text.contains("SecretAccount"));
        let lines: Vec<serde_json::Value> = text
            .lines()
            .map(|line| serde_json::from_str(line).unwrap())
            .collect();
        assert_eq!(lines[0]["event"], "process_panic");
        assert_eq!(lines[0]["counts"]["source_line"], 371);
        assert!(
            lines[0]["reason"]
                .as_str()
                .unwrap()
                .ends_with("runner.rs_371")
        );
        assert_eq!(lines[1]["reason"], "private_note.rs_42");
        assert_eq!(lines[2]["event"], "hotkey_startup");
        assert_eq!(lines[2]["outcome"], "failed");
        assert_eq!(lines[2]["reason"], "conflict_silent");
        assert_eq!(lines[2]["counts"]["configured"], 2);
        assert_eq!(lines[2]["counts"]["active"], 1);
        assert_eq!(lines[2]["counts"]["conflicts"], 1);
        assert_eq!(lines[3]["event"], "capture_completed");
        assert_eq!(lines[3]["reason"], "clipboard_capture");
    }

    #[test]
    fn sanitize_panic_location_strips_users_account_before_src() {
        let win_src = sanitize_panic_location(r"C:\Users\SecretAccount\src\main.rs", 42);
        assert_eq!(win_src, "src.main.rs_42");
        assert!(!win_src.to_ascii_lowercase().contains("secretaccount"));

        let root_users = sanitize_panic_location(r"\users\SecretAccount\src\main.rs", 99);
        assert_eq!(root_users, "src.main.rs_99");
        assert!(!root_users.to_ascii_lowercase().contains("secretaccount"));

        let repo_users_mod = sanitize_panic_location(r"crates\stet-desktop\src\users\mod.rs", 7);
        assert_eq!(repo_users_mod, "stet-desktop.src.users.mod.rs_7");

        let root = std::env::temp_dir().join(format!(
            "stet-panic-user-src-{}",
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&root).unwrap();
        let events = RuntimeEvents::new(&root);
        events.record_panic(r"C:\Users\SecretAccount\src\main.rs", 42);
        let text = std::fs::read_to_string(root.join("logs/events.jsonl")).unwrap();
        assert!(!text.to_ascii_lowercase().contains("secretaccount"));
        let record: serde_json::Value = serde_json::from_str(text.trim()).unwrap();
        assert_eq!(record["event"], "process_panic");
        assert_eq!(record["reason"], "src.main.rs_42");
        assert_eq!(record["counts"]["source_line"], 42);
    }

    #[test]
    fn delivery_normalization_covers_stale_job_sidecar_and_readback_counts() {
        let root = std::env::temp_dir().join(format!(
            "stet-delivery-norm-{}",
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&root).unwrap();
        let events = RuntimeEvents::new(&root);
        let checks = serde_json::json!({
            "readback_seen_document": true,
            "readback_prefix_matched": true,
            "readback_suffix_matched": false,
            "readback_middle_matched": false,
            "readback_doc_changed_from_original": true,
            "readback_observed_units": 42,
        });
        events
            .record_delivery("refused(stale_job) during replace", &checks)
            .unwrap();
        events
            .record_delivery(
                "refused(shortcut_target_changed) during replace; extra",
                &serde_json::json!({}),
            )
            .unwrap();
        events
            .record_delivery(
                "sidecar `replace` exceeded its 3s budget",
                &serde_json::json!({}),
            )
            .unwrap();
        events
            .record_model_hardware(
                "model_ready",
                RoutineOutcome::Completed,
                &serde_json::json!({
                    "placement": "cpu",
                    "layers_on_gpu": 0,
                    "total_layers": 24,
                    "cpu_model_bytes": 104_857_600,
                    "gpu_model_bytes": 0,
                    "fell_back_to_cpu": true,
                    "live_gpu_active": false,
                }),
            )
            .unwrap();

        let text = std::fs::read_to_string(root.join("logs/events.jsonl")).unwrap();
        let lines: Vec<serde_json::Value> = text
            .lines()
            .map(|line| serde_json::from_str(line).unwrap())
            .collect();
        assert_eq!(lines[0]["reason"], "stale_job");
        assert_eq!(lines[0]["counts"]["readback_seen_document"], 1);
        assert_eq!(lines[0]["counts"]["readback_suffix_matched"], 0);
        assert_eq!(lines[0]["counts"]["readback_doc_changed_from_original"], 1);
        assert_eq!(lines[0]["counts"]["readback_observed_units"], 42);
        assert_eq!(lines[1]["reason"], "shortcut_target_changed");
        assert_eq!(lines[2]["reason"], "sidecar_timeout");
        assert_eq!(lines[3]["event"], "model_ready");
        assert_eq!(lines[3]["reason"], "cpu");
        assert_eq!(lines[3]["counts"]["layers_on_gpu"], 0);
        assert_eq!(lines[3]["counts"]["total_layers"], 24);
        assert_eq!(lines[3]["counts"]["cpu_mib"], 100);
        assert_eq!(lines[3]["counts"]["gpu_mib"], 0);
        assert_eq!(lines[3]["counts"]["fell_back_to_cpu"], 1);
        assert_eq!(lines[3]["counts"]["live_gpu_active"], 0);
    }

    #[test]
    fn capture_refusal_records_valid_stage_and_ignores_invalid_stage() {
        let root = std::env::temp_dir().join(format!(
            "stet-capture-stage-{}",
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&root).unwrap();
        let events = RuntimeEvents::new(&root);
        events
            .record_capture_refusal(
                "ambiguous",
                Some(50004),
                None,
                Some("text_pattern_ambiguous_repeated"),
            )
            .unwrap();
        events
            .record_capture_refusal("ambiguous", Some(50004), None, Some("Invalid Stage!"))
            .unwrap();
        let text = std::fs::read_to_string(root.join("logs/events.jsonl")).unwrap();
        let lines: Vec<serde_json::Value> = text
            .lines()
            .map(|line| serde_json::from_str(line).unwrap())
            .collect();
        assert_eq!(lines[0]["event"], "capture_refused");
        assert_eq!(lines[0]["reason"], "ambiguous");
        assert_eq!(lines[0]["counts"]["uia_control_type"], 50004);
        assert_eq!(
            lines[0]["counts"]["stage_text_pattern_ambiguous_repeated"],
            1
        );
        assert!(lines[1]["counts"].get("stage_Invalid Stage!").is_none());
    }
}
