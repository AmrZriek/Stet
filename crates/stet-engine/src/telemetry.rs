//! Narrow startup-log filtering for the owned backend.
//!
//! The child can write arbitrary text, including model paths and prompt content. This module
//! never retains a log line: it keeps only the small set of hardware facts named below, and
//! anything else is consumed and discarded immediately.

use crate::FlashAttention;
use serde_json::{Value, json};

const MAX_LINE_BYTES: usize = 4096;
const MAX_DEVICE_BYTES: usize = 32;
const MAX_DEVICES: usize = 8;
const KNOWN_PREFIXES: [&str; 3] = ["llama_model_loader: ", "load_tensors: ", "llama_context: "];

/// What the backend itself reported at startup. Missing fields stay empty; requested launch
/// flags are never copied into this structure.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct HardwareObservation {
    pub layers_on_gpu: Option<u32>,
    pub total_layers: Option<u32>,
    pub devices: Vec<String>,
    pub flash_attention: Option<FlashAttention>,
    pub flash_note: Option<&'static str>,
    /// Model bytes the backend placed in system memory (its `CPU_Mapped` buffers).
    /// A non-zero sum means the launch is hybrid even when every layer is "on GPU".
    pub cpu_model_bytes: Option<u64>,
    /// Model bytes the backend placed in device buffers (its `CUDA<n>` model buffer).
    pub gpu_model_bytes: Option<u64>,
    /// Reports from stdout and stderr disagreed, or a bounded set overflowed.
    pub ambiguous: bool,
}

impl HardwareObservation {
    pub fn is_observed(&self) -> bool {
        self.layers_on_gpu.is_some()
            || self.total_layers.is_some()
            || !self.devices.is_empty()
            || self.flash_attention.is_some()
            || self.cpu_model_bytes.is_some()
            || self.gpu_model_bytes.is_some()
            || self.ambiguous
    }

    pub fn device(&self) -> Option<&str> {
        (self.devices.len() == 1).then(|| self.devices[0].as_str())
    }

    /// Runtime placement derived strictly from observed startup telemetry and CPU fallback state.
    pub fn placement(&self, fell_back_to_cpu: bool) -> &'static str {
        if fell_back_to_cpu {
            return "cpu";
        }
        let has_gpu = self.gpu_model_bytes.is_some_and(|bytes| bytes > 0)
            || self.layers_on_gpu.is_some_and(|layers| layers > 0)
            || self
                .devices
                .iter()
                .any(|device| device.starts_with("CUDA") || device.starts_with("MTL"));
        let has_cpu = self.cpu_model_bytes.is_some_and(|bytes| bytes > 0)
            || self.devices.iter().any(|device| device == "CPU");
        let partial_layers = matches!(
            (self.layers_on_gpu, self.total_layers),
            (Some(gpu), Some(total)) if gpu > 0 && gpu < total
        );
        if has_gpu && (has_cpu || partial_layers) {
            "hybrid"
        } else if has_gpu {
            "gpu"
        } else if has_cpu || self.layers_on_gpu == Some(0) {
            "cpu"
        } else {
            "unknown"
        }
    }

    /// The honest UI/diagnostic surface. `unknown` means the backend did not report a fact;
    /// it does not mean the requested flag was applied.
    pub fn report(&self) -> Value {
        json!({
            "status": if self.is_observed() { "observed" } else { "unknown" },
            "source": if self.is_observed() { json!("startup-log") } else { Value::Null },
            "layers_on_gpu": self.layers_on_gpu,
            "total_layers": self.total_layers,
            "device": self.device(),
            "devices": self.devices,
            "mixed": self.ambiguous || self.devices.len() > 1,
            "placement": self.placement(false),
            "flash_attention": self.flash_attention.map(FlashAttention::as_flag),
            "flash_note": self.flash_note,
            "cpu_model_bytes": self.cpu_model_bytes,
            "gpu_model_bytes": self.gpu_model_bytes,
        })
    }

    fn add_device(&mut self, device: String) {
        if !self.devices.contains(&device) {
            if self.devices.len() < MAX_DEVICES {
                self.devices.push(device);
            } else {
                self.ambiguous = true;
            }
        }
    }

    /// Merge two independent stream observations without joining their raw bytes.
    pub(crate) fn merge(left: &Self, right: &Self) -> Self {
        let mut merged = Self::default();
        match (left.layers_on_gpu, right.layers_on_gpu) {
            (Some(a), Some(b)) if a == b => merged.layers_on_gpu = Some(a),
            (Some(_), Some(_)) => merged.ambiguous = true,
            (Some(a), None) => merged.layers_on_gpu = Some(a),
            (None, Some(b)) => merged.layers_on_gpu = Some(b),
            (None, None) => {}
        }
        match (left.total_layers, right.total_layers) {
            (Some(a), Some(b)) if a == b => merged.total_layers = Some(a),
            (Some(_), Some(_)) => merged.ambiguous = true,
            (Some(a), None) => merged.total_layers = Some(a),
            (None, Some(b)) => merged.total_layers = Some(b),
            (None, None) => {}
        }
        for device in left.devices.iter().chain(right.devices.iter()) {
            merged.add_device(device.clone());
        }
        match (left.flash_attention, right.flash_attention) {
            (Some(a), Some(b)) if a == b => merged.flash_attention = Some(a),
            (Some(_), Some(_)) => merged.ambiguous = true,
            (Some(a), None) => merged.flash_attention = Some(a),
            (None, Some(b)) => merged.flash_attention = Some(b),
            (None, None) => {}
        }
        // A model buffer sum is a whole-launch total; when both streams carried
        // buffer lines they describe the same load, so the larger total is the
        // coherent one, never the sum of two copies.
        merged.cpu_model_bytes = match (left.cpu_model_bytes, right.cpu_model_bytes) {
            (Some(a), Some(b)) => Some(a.max(b)),
            (Some(a), None) => Some(a),
            (None, Some(b)) => Some(b),
            (None, None) => None,
        };
        merged.gpu_model_bytes = match (left.gpu_model_bytes, right.gpu_model_bytes) {
            (Some(a), Some(b)) => Some(a.max(b)),
            (Some(a), None) => Some(a),
            (None, Some(b)) => Some(b),
            (None, None) => None,
        };
        match (left.flash_note, right.flash_note) {
            (Some(a), Some(b)) if a == b => merged.flash_note = Some(a),
            (Some(_), Some(_)) => merged.ambiguous = true,
            (Some(note), None) | (None, Some(note)) => merged.flash_note = Some(note),
            (None, None) => {}
        }
        merged.ambiguous |= left.ambiguous || right.ambiguous;
        merged
    }
}

/// Bounded line assembler. A line longer than the cap is discarded through its newline rather
/// than growing memory or being partially interpreted. One instance exists per stream.
#[derive(Default)]
pub(crate) struct LineFilter {
    line: Vec<u8>,
    discarding: bool,
    observation: HardwareObservation,
    unsupported_architecture: bool,
}

impl LineFilter {
    pub(crate) fn push(&mut self, bytes: &[u8]) {
        for &byte in bytes {
            match byte {
                b'\n' => {
                    if !self.discarding {
                        self.finish_line();
                    }
                    self.line.clear();
                    self.discarding = false;
                }
                b'\r' => {}
                _ if self.discarding => {}
                _ if self.line.len() < MAX_LINE_BYTES => self.line.push(byte),
                _ => {
                    self.line.clear();
                    self.discarding = true;
                }
            }
        }
    }

    pub(crate) fn finish(&mut self) {
        if !self.discarding {
            self.finish_line();
        }
        self.line.clear();
        self.discarding = false;
    }

    pub(crate) fn abandon(&mut self) {
        self.line.clear();
        self.discarding = false;
    }

    pub(crate) fn observation(&self) -> &HardwareObservation {
        &self.observation
    }

    pub(crate) fn unsupported_architecture(&self) -> bool {
        self.unsupported_architecture
    }

    fn finish_line(&mut self) {
        if self.line.is_empty() {
            return;
        }
        let Ok(text) = std::str::from_utf8(&self.line) else {
            return;
        };
        // Recognize one reviewed fatal startup line, retain only a boolean category.
        // Arbitrary user/model text and even the architecture identifier are discarded.
        if let Some(architecture) = text
            .strip_prefix("llama_model_load: error loading model: unknown model architecture: '")
            .and_then(|rest| rest.strip_suffix('\''))
            && !architecture.is_empty()
            && architecture.len() <= 64
            && architecture
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_')
        {
            self.unsupported_architecture = true;
        }
        parse_hardware_line(text, &mut self.observation);
    }
}

/// Parse only known pinned-backend message formats. A malformed/foreign line is ignored in
/// full; it can never create a device capability or crash the drain thread.
pub(crate) fn parse_hardware_line(line: &str, observation: &mut HardwareObservation) {
    let trimmed = line.trim();
    if trimmed.is_empty()
        || trimmed
            .chars()
            .any(|character| character.is_control() && character != '\t')
    {
        return;
    }
    let Some(rest) = KNOWN_PREFIXES
        .iter()
        .find_map(|prefix| trimmed.strip_prefix(prefix))
    else {
        return;
    };
    let rest = rest.trim_start();

    if let Some((place, bytes)) = model_buffer_size(rest) {
        match place {
            BufferPlace::Cpu => {
                observation.cpu_model_bytes = Some(
                    observation
                        .cpu_model_bytes
                        .unwrap_or(0)
                        .saturating_add(bytes),
                );
            }
            BufferPlace::Device => {
                observation.gpu_model_bytes = Some(
                    observation
                        .gpu_model_bytes
                        .unwrap_or(0)
                        .saturating_add(bytes),
                );
            }
        }
        return;
    }

    if let Some((on_gpu, total)) = offloaded_layers(rest) {
        observation.layers_on_gpu = Some(on_gpu);
        observation.total_layers = Some(total);
        return;
    }

    if let Some(device) = assigned_device(rest) {
        observation.add_device(device);
        return;
    }

    if let Some(value) = flash_value(rest) {
        observation.flash_attention = Some(value);
        observation.flash_note = None;
    } else if rest.starts_with("flash attention disabled") {
        observation.flash_attention = Some(FlashAttention::Off);
        observation.flash_note = Some("backend reported Flash Attention disabled");
    } else if rest.starts_with("flash attention is not supported")
        || rest.starts_with("flash attention not supported")
    {
        observation.flash_attention = Some(FlashAttention::Off);
        observation.flash_note = Some("backend reported Flash Attention unsupported");
    }
}

/// Where a `load_tensors:` model-buffer line put its bytes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum BufferPlace {
    Cpu,
    Device,
}

/// Parse one `load_tensors:` model-buffer size line. The backend reports the
/// MoE/expert tensors it keeps in system memory this way even when every layer
/// counts as "offloaded", which is exactly the hybrid case a layer count hides.
fn model_buffer_size(rest: &str) -> Option<(BufferPlace, u64)> {
    let (head, tail) = rest.split_once(" model buffer size =")?;
    let place = if matches!(head, "CPU" | "CPU_Mapped" | "CPU_REPACK" | "CUDA_Host") {
        BufferPlace::Cpu
    } else if let Some(index) = head.strip_prefix("CUDA")
        && !index.is_empty()
        && index.bytes().all(|byte| byte.is_ascii_digit())
    {
        BufferPlace::Device
    } else if let Some(index) = head
        .strip_prefix("MTL")
        .and_then(|rest| rest.strip_suffix("_Mapped").or(Some(rest)))
        && !index.is_empty()
        && index.bytes().all(|byte| byte.is_ascii_digit())
    {
        // macOS llama.cpp Metal model buffer: `MTL0_Mapped model buffer size = ...`.
        BufferPlace::Device
    } else {
        return None;
    };
    let value = tail.trim();
    let (number, unit) = value.split_once(' ')?;
    let number: f64 = number.parse().ok()?;
    let multiplier: u64 = match unit.trim() {
        "B" => 1,
        "KiB" => 1024,
        "MiB" => 1024 * 1024,
        "GiB" => 1024 * 1024 * 1024,
        _ => return None,
    };
    if !number.is_finite() || number < 0.0 {
        return None;
    }
    Some((place, (number * multiplier as f64) as u64))
}

fn offloaded_layers(rest: &str) -> Option<(u32, u32)> {
    let count = rest
        .strip_prefix("offloaded ")?
        .strip_suffix(" layers to GPU")?;
    let (on_gpu, total) = count.split_once('/')?;
    let on_gpu = on_gpu.parse::<u32>().ok()?;
    let total = total.parse::<u32>().ok()?;
    if total == 0 || on_gpu > total {
        return None;
    }
    Some((on_gpu, total))
}

fn assigned_device(rest: &str) -> Option<String> {
    let rest = rest
        .strip_prefix("layer ")?
        .split_once(" assigned to device ")?
        .1;
    let token = rest.split(',').next()?.trim();
    if token.is_empty() || token.len() > MAX_DEVICE_BYTES || !known_device(token) {
        return None;
    }
    Some(token.to_owned())
}

fn known_device(token: &str) -> bool {
    if token == "CPU" {
        return true;
    }
    let suffix = token
        .strip_prefix("CUDA")
        .or_else(|| token.strip_prefix("MTL"));
    suffix.is_some_and(|suffix| {
        !suffix.is_empty() && suffix.bytes().all(|byte| byte.is_ascii_digit())
    })
}

fn flash_value(rest: &str) -> Option<FlashAttention> {
    let rest = rest.strip_prefix("flash_attn")?;
    let value = rest.split_once('=')?.1.split_whitespace().next()?;
    match value.trim_matches(|character: char| !character.is_ascii_alphanumeric()) {
        "1" | "on" | "true" | "enabled" => Some(FlashAttention::On),
        "0" | "off" | "false" | "disabled" => Some(FlashAttention::Off),
        "auto" => Some(FlashAttention::Auto),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn observe(lines: &[&str]) -> HardwareObservation {
        let mut filter = LineFilter::default();
        for line in lines {
            filter.push(line.as_bytes());
            filter.push(b"\n");
        }
        filter.finish();
        filter.observation().clone()
    }

    #[test]
    fn macos_metal_buffers_and_layers_are_observed_as_gpu_residency() {
        let observed = observe(&[
            "load_tensors: offloaded 25/25 layers to GPU",
            "load_tensors:   CPU_Mapped model buffer size =   265.62 MiB",
            "load_tensors:  MTL0_Mapped model buffer size =  1278.93 MiB",
        ]);
        assert_eq!(observed.layers_on_gpu, Some(25));
        assert_eq!(observed.total_layers, Some(25));
        assert!(observed.cpu_model_bytes.unwrap() > 200_000_000);
        assert!(observed.gpu_model_bytes.unwrap() > 1_000_000_000);
        assert_eq!(observed.placement(false), "hybrid");
        assert_eq!(observed.report()["status"], "observed");
    }

    #[test]
    fn reviewed_hardware_messages_use_enabled_and_disabled() {
        let observed = observe(&[
            "load_tensors: offloaded 12/34 layers to GPU",
            "llama_context: flash_attn            = enabled",
        ]);
        assert_eq!(observed.layers_on_gpu, Some(12));
        assert_eq!(observed.total_layers, Some(34));
        assert_eq!(observed.flash_attention, Some(FlashAttention::On));
        assert_eq!(
            observe(&["llama_context: flash_attn = disabled"]).flash_attention,
            Some(FlashAttention::Off)
        );
    }

    #[test]
    fn parses_only_known_hardware_facts_and_ignores_content() {
        let observation = observe(&[
            "llama_model_loader: model path E:/private/model.gguf",
            "load_tensors: layer   0 assigned to device CUDA0, is_swa = 0",
            "load_tensors: layer  33 assigned to device CUDA0, is_swa = 0",
            "llama_model_loader: offloaded 33/33 layers to GPU",
            "llama_model_loader: flash_attn            = 1",
            "prompt text must never become a hardware fact",
        ]);
        assert_eq!(observation.layers_on_gpu, Some(33));
        assert_eq!(observation.total_layers, Some(33));
        assert_eq!(observation.device(), Some("CUDA0"));
        assert_eq!(observation.flash_attention, Some(FlashAttention::On));
        assert!(observation.flash_note.is_none());
    }

    #[test]
    fn unknown_prefixes_and_arbitrary_tokens_grant_nothing() {
        let observation = observe(&[
            "prompt: offloaded 33/33 layers to GPU",
            "path: assigned to device SECRET",
            "load_tensors: layer 0 assigned to device SECRET, is_swa = 0",
            "llama_model_loader: offloaded 9/3 layers to GPU",
            "llama_model_loader: offloaded nope/3 layers to GPU",
            "llama_model_loader: flash_attn = maybe",
            "llama_model_loader: flash attention is not supported by the current backend",
        ]);
        assert!(observation.layers_on_gpu.is_none());
        assert!(observation.device().is_none());
        assert!(observation.devices.is_empty());
        assert_eq!(observation.flash_attention, Some(FlashAttention::Off));
        assert_eq!(
            observation.flash_note,
            Some("backend reported Flash Attention unsupported")
        );
    }

    #[test]
    fn mixed_device_reports_are_explicit_not_last_wins() {
        let observation = observe(&[
            "load_tensors: layer 0 assigned to device CUDA0, is_swa = 0",
            "load_tensors: layer 33 assigned to device CPU, is_swa = 0",
        ]);
        assert_eq!(observation.devices, ["CUDA0", "CPU"]);
        assert!(observation.device().is_none());
        assert!(!observation.ambiguous);
    }

    #[test]
    fn long_lines_are_discarded_whole_and_unknown_stays_unknown() {
        let mut filter = LineFilter::default();
        filter.push(&vec![b'x'; MAX_LINE_BYTES + 10]);
        filter.push(b"\n");
        filter.push(b"llama_model_loader: offloaded 2/4 layers to GPU\n");
        filter.finish();
        assert_eq!(filter.observation().layers_on_gpu, Some(2));
        assert_eq!(filter.observation().total_layers, Some(4));

        let empty = LineFilter::default().observation().report();
        assert_eq!(empty["status"], "unknown");
        assert!(empty["layers_on_gpu"].is_null());
    }

    #[test]
    fn model_buffer_sizes_disclose_hybrid_offload() {
        let observation = observe(&[
            "load_tensors:   CPU_Mapped model buffer size =   188.88 MiB",
            "load_tensors:   CPU_Mapped model buffer size =    54.00 MiB",
            "load_tensors:        CUDA0 model buffer size =  3884.82 MiB",
            "load_tensors: offloaded 25/25 layers to GPU",
        ]);
        assert_eq!(observation.layers_on_gpu, Some(25));
        let cpu = observation.cpu_model_bytes.expect("cpu buffers summed");
        assert!((cpu as f64 / 1_048_576.0 - 242.88).abs() < 0.01, "{cpu}");
        let gpu = observation.gpu_model_bytes.expect("device buffer read");
        assert!((gpu as f64 / 1_048_576.0 - 3884.82).abs() < 0.01, "{gpu}");
        let report = observation.report();
        assert_eq!(report["cpu_model_bytes"], cpu);
        assert_eq!(report["gpu_model_bytes"], gpu);
        assert_eq!(report["status"], "observed");
    }

    #[test]
    fn unrelated_buffer_lines_and_bad_units_are_ignored() {
        let observation = observe(&[
            "load_tensors:   CPU_Mapped buffer size = 54.00 MiB",
            "load_tensors:   CPU_Mapped model buffer size = big MiB",
            "load_tensors:   CPU_Mapped model buffer size = 54.00 XB",
            "load_tensors:   CPU7 model buffer size = 54.00 MiB",
        ]);
        assert!(observation.cpu_model_bytes.is_none());
        assert!(observation.gpu_model_bytes.is_none());
        assert!(!observation.is_observed());
    }

    #[test]
    fn cross_stream_partials_do_not_join_into_a_fact() {
        let mut stdout = LineFilter::default();
        let mut stderr = LineFilter::default();
        stdout.push(b"llama_model_loader: offloa");
        stderr.push(b"ded 33/33 layers to GPU\n");
        assert!(stdout.observation().layers_on_gpu.is_none());
        assert!(stderr.observation().layers_on_gpu.is_none());
        let merged = HardwareObservation::merge(stdout.observation(), stderr.observation());
        assert!(merged.layers_on_gpu.is_none());

        stdout.push(b"\nllama_model_loader: offloaded 2/2 layers to GPU\n");
        stderr.push(b"load_tensors: layer 0 assigned to device CUDA0, is_swa = 0\n");
        let merged = HardwareObservation::merge(stdout.observation(), stderr.observation());
        assert_eq!(merged.layers_on_gpu, Some(2));
        assert_eq!(merged.device(), Some("CUDA0"));
    }

    #[test]
    fn model_buffer_sizes_include_cpu_repack_and_cuda_host_and_report_placement() {
        let mut cpu_only = LineFilter::default();
        for line in [
            "load_tensors: offloaded 0/33 layers to GPU\n",
            "load_tensors: layer   0 assigned to device CPU, is_swa = 0\n",
            "load_tensors:   CPU model buffer size = 1024.00 MiB\n",
            "load_tensors:   CPU_REPACK model buffer size = 512.00 MiB\n",
            "load_tensors:   CUDA_Host model buffer size = 256.00 MiB\n",
        ] {
            cpu_only.push(line.as_bytes());
        }
        cpu_only.finish();
        let cpu_obs = cpu_only.observation();
        let mib = 1024_u64 * 1024;
        assert_eq!(cpu_obs.cpu_model_bytes, Some((1024 + 512 + 256) * mib));
        assert_eq!(cpu_obs.gpu_model_bytes, None);
        assert_eq!(cpu_obs.placement(false), "cpu");
        assert_eq!(cpu_obs.report()["placement"], "cpu");

        let mut hybrid = LineFilter::default();
        for line in [
            "load_tensors: offloaded 33/33 layers to GPU\n",
            "load_tensors: layer   0 assigned to device CUDA0, is_swa = 0\n",
            "load_tensors:   CUDA0 model buffer size = 1500.00 MiB\n",
            "load_tensors:   CPU_Mapped model buffer size = 3500.00 MiB\n",
        ] {
            hybrid.push(line.as_bytes());
        }
        hybrid.finish();
        let hybrid_obs = hybrid.observation();
        assert_eq!(hybrid_obs.placement(false), "hybrid");
        assert_eq!(hybrid_obs.report()["placement"], "hybrid");
        assert_eq!(hybrid_obs.placement(true), "cpu");

        let mut partial = LineFilter::default();
        partial.push(b"load_tensors: offloaded 12/33 layers to GPU\n");
        partial.finish();
        assert_eq!(partial.observation().placement(false), "hybrid");

        let mut gpu_only = LineFilter::default();
        for line in [
            "load_tensors: offloaded 33/33 layers to GPU\n",
            "load_tensors: layer   0 assigned to device CUDA0, is_swa = 0\n",
            "load_tensors:   CUDA0 model buffer size = 2400.00 MiB\n",
        ] {
            gpu_only.push(line.as_bytes());
        }
        gpu_only.finish();
        assert_eq!(gpu_only.observation().placement(false), "gpu");

        let unknown = HardwareObservation::default();
        assert_eq!(unknown.placement(false), "unknown");
        assert_eq!(unknown.placement(true), "cpu");
    }
}
