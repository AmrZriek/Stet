use crate::EngineError;
use serde_json::Value;
use std::io::{BufRead, BufReader, Read};
use stet_v2_core::correction::CorrectionError;

pub struct Output {
    pub text: String,
    pub finish: String,
    pub usage: Value,
}

/// Shared decoder for blocking regression readers and cancellable async HTTP.
pub struct Decoder {
    total: usize,
    limit: usize,
    pending: Vec<u8>,
    data: String,
    output: Output,
    done: bool,
    retain_length: bool,
}
impl Decoder {
    pub fn new(limit: usize) -> Self {
        Self {
            total: 0,
            limit,
            pending: Vec::new(),
            data: String::new(),
            output: Output {
                text: String::new(),
                finish: String::new(),
                usage: Value::Null,
            },
            done: false,
            retain_length: false,
        }
    }
    // Only the correction scheduler may inspect a length finish for a bounded
    // regeneration. The ordinary decoder still refuses it immediately.
    pub(crate) fn for_correction(limit: usize) -> Self {
        Self {
            retain_length: true,
            ..Self::new(limit)
        }
    }
    pub fn push(
        &mut self,
        bytes: &[u8],
        mut display: impl FnMut(&str) -> bool,
    ) -> Result<Option<Output>, EngineError> {
        if self.done {
            return Err(EngineError::Protocol);
        }
        self.total = self
            .total
            .checked_add(bytes.len())
            .ok_or(EngineError::ResponseTooLarge)?;
        if self.total > self.limit {
            return Err(EngineError::ResponseTooLarge);
        }
        self.pending.extend_from_slice(bytes);
        let mut cursor = 0;
        let mut finished = None;
        while let Some(rel_end) = self.pending[cursor..].iter().position(|b| *b == b'\n') {
            let end = cursor + rel_end;
            let line = match std::str::from_utf8(&self.pending[cursor..=end]) {
                Ok(line) => line.to_owned(),
                Err(_) => {
                    self.pending.drain(..=end);
                    return Err(EngineError::Protocol);
                }
            };
            cursor = end + 1;
            if let Some(output) = self.line(&line, &mut display)? {
                self.done = true;
                finished = Some(output);
                break;
            }
        }
        if cursor > 0 {
            self.pending.drain(..cursor);
        }
        if let Some(output) = finished {
            if !self.pending.is_empty() {
                return Err(EngineError::Protocol);
            }
            return Ok(Some(output));
        }
        Ok(None)
    }
    fn line(
        &mut self,
        line: &str,
        mut display: impl FnMut(&str) -> bool,
    ) -> Result<Option<Output>, EngineError> {
        let line = line.trim_end_matches(['\r', '\n']);
        if !line.is_empty() {
            if let Some(value) = line.strip_prefix("data:") {
                if !self.data.is_empty() {
                    self.data.push('\n');
                }
                self.data.push_str(value.strip_prefix(' ').unwrap_or(value));
            } else if !line.starts_with(':')
                && !line.starts_with("event:")
                && !line.starts_with("id:")
                && !line.starts_with("retry:")
            {
                return Err(EngineError::Protocol);
            }
            return Ok(None);
        }
        if self.data.is_empty() {
            return Ok(None);
        }
        let event = std::mem::take(&mut self.data);
        if event == "[DONE]" {
            return if self.output.finish == "stop"
                || (self.retain_length && self.output.finish == "length")
            {
                Ok(Some(std::mem::replace(
                    &mut self.output,
                    Output {
                        text: String::new(),
                        finish: String::new(),
                        usage: Value::Null,
                    },
                )))
            } else {
                Err(EngineError::Protocol)
            };
        }
        let value: Value = serde_json::from_str(&event).map_err(|_| EngineError::Protocol)?;
        if value.get("error").is_some() {
            return Err(EngineError::Protocol);
        }
        let choices = value["choices"].as_array().ok_or(EngineError::Protocol)?;
        if choices.is_empty() {
            if self.output.finish.is_empty() || value["usage"].is_null() {
                return Err(EngineError::Protocol);
            }
            self.output.usage = value["usage"].clone();
            return Ok(None);
        }
        if choices.len() != 1
            || choices[0]["index"].as_u64() != Some(0)
            || !self.output.finish.is_empty()
        {
            return Err(EngineError::Protocol);
        }
        let choice = &choices[0];
        let delta = choice["delta"].as_object().ok_or(EngineError::Protocol)?;
        for field in [
            "tool_calls",
            "function_call",
            "reasoning_content",
            "reasoning",
        ] {
            if delta.get(field).is_some_and(|v| {
                !v.is_null()
                    && v.as_str() != Some("")
                    && !v.as_array().is_some_and(Vec::is_empty)
                    && !v.as_object().is_some_and(serde_json::Map::is_empty)
            }) {
                // No tool call or reasoning envelope was requested, so the reply is not a
                // correction. It is well formed, so this is a job-level protocol failure:
                // the next job may use the same healthy backend.
                return Err(EngineError::Admission(CorrectionError::ProtocolFailure));
            }
        }
        if delta
            .get("role")
            .is_some_and(|v| !v.is_null() && v.as_str() != Some("assistant"))
        {
            return Err(EngineError::Protocol);
        }
        if let Some(content) = delta.get("content")
            && !content.is_null()
        {
            // A reported finish ends the completion. Appending later content would splice a
            // second completion onto an already finished one, so it is a protocol fault.
            if !self.output.finish.is_empty() {
                return Err(EngineError::Protocol);
            }
            let content = content.as_str().ok_or(EngineError::Protocol)?;
            if !display(content) {
                return Err(EngineError::Cancelled);
            }
            self.output.text.push_str(content);
        }
        if let Some(finish) = choice.get("finish_reason")
            && !finish.is_null()
        {
            // Every backend-reported finish reason has one explicit outcome. Only the
            // supported text finish can grant a complete correction; the others are
            // well-formed completions that must never be admitted, and none of them is
            // evidence that the owned backend itself is unhealthy.
            match finish.as_str().ok_or(EngineError::Protocol)? {
                "stop" => self.output.finish = "stop".to_owned(),
                "length" if self.retain_length => self.output.finish = "length".to_owned(),
                // A token-limit or content-filtered completion is a valid server response
                // about this document, but the result is incomplete by definition.
                "length" | "content_filter" => {
                    return Err(EngineError::Admission(CorrectionError::IncompleteOutput));
                }
                // Tool/function envelopes were never requested and are not a correction.
                "tool_calls" | "function_call" => {
                    return Err(EngineError::Admission(CorrectionError::ProtocolFailure));
                }
                // Any other backend-reported reason is an explicit non-admitted
                // completion: the request succeeded but the result is unusable.
                _ => return Err(EngineError::Admission(CorrectionError::ProtocolFailure)),
            }
        }
        if !value["usage"].is_null() {
            self.output.usage = value["usage"].clone();
        }
        Ok(None)
    }
}

/// EOF before the supported finish and DONE is never an eligible document.
pub fn read(
    reader: impl Read,
    limit: usize,
    mut display: impl FnMut(&str) -> bool,
) -> Result<Output, EngineError> {
    let mut reader = BufReader::new(reader.take(limit as u64 + 1));
    let mut decoder = Decoder::new(limit);
    loop {
        let bytes = reader.fill_buf().map_err(|_| EngineError::Protocol)?;
        if bytes.is_empty() {
            return Err(EngineError::Protocol);
        }
        let count = bytes.len();
        if let Some(output) = decoder.push(bytes, &mut display)? {
            return Ok(output);
        }
        reader.consume(count);
    }
}
