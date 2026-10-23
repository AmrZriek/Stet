//! Bounded operational evidence. Only codes, numeric facts and a binary digest
//! enter this log; correction content remains a separate opt-in facility.
use sha2::{Digest, Sha256};
use std::{
    io::Read,
    path::Path,
    sync::{Arc, Mutex},
    time::{Duration, SystemTime, UNIX_EPOCH},
};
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
        EngineError::Admission(_) => "admission",
    }
}
