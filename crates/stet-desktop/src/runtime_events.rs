//! Bounded operational evidence. Only codes, numeric facts and a binary digest
//! enter this log; correction content remains a separate opt-in facility.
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
        let code = outcome
            .strip_prefix("refused(")
            .and_then(|s| s.strip_suffix(')'))
            .unwrap_or(outcome);
        let code = if !code.is_empty()
            && code.len() <= 64
            && code.bytes().all(|b| b.is_ascii_lowercase() || b == b'_')
        {
            code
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
        ] {
            if let Some(value) = checks[key].as_bool() {
                record = record
                    .count(key, u64::from(value))
                    .map_err(|e| e.to_string())?;
            }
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
    pub fn record_panic(&self, line: u32) {
        if let Ok(log) = self.0.try_lock()
            && let Ok(record) = Self::record_value(
                "process_panic",
                RoutineOutcome::Failed,
                Some("panic"),
                Duration::ZERO,
            )
            && let Ok(record) = record.count("source_line", u64::from(line))
        {
            let _ = Self::append(&log, &record);
        }
    }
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

pub fn admission_code(error: &CorrectionError) -> &'static str {
    match error {
        CorrectionError::StaleResult => "admission_stale_result",
        CorrectionError::IncompleteOutput => "admission_incomplete_output",
        CorrectionError::ProtocolFailure => "admission_protocol_failure",
        CorrectionError::Cancelled => "admission_cancelled",
        CorrectionError::AlreadyAttempted => "admission_already_attempted",
        CorrectionError::NotComplete => "admission_not_complete",
        CorrectionError::Protection(error) => match error {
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
        },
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
}
