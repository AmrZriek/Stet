//! Requested launch-hardware flags and diagnostics. These call the production argument
//! builder and report helper directly; no model or service is started.
use super::*;
use crate::hardware::{BackendLauncher, Capability, resolve};
use std::path::PathBuf;

fn config() -> BackendConfig {
    BackendConfig {
        executable: PathBuf::from("llama-server.exe"),
        model: PathBuf::from("model.gguf"),
        context: 8192,
        loading_budget: Duration::from_secs(5),
        request_budget: Duration::from_secs(5),
    }
}

fn flag<'a>(args: &'a [String], name: &str) -> &'a str {
    let position = args
        .iter()
        .position(|argument| argument == name)
        .unwrap_or_else(|| panic!("missing {name}"));
    args.get(position + 1)
        .unwrap_or_else(|| panic!("missing value for {name}"))
}

fn resolved(hardware: LaunchHardware, device: BackendDevice) -> ResolvedLaunch {
    resolve(
        LaunchRequest { hardware, device },
        Capability {
            help: String::new(),
            cuda_device: Some("CUDA0".into()),
            supports_launch_flags: true,
            launcher: BackendLauncher::Direct,
        },
    )
    .unwrap()
}

#[test]
fn unified_launcher_prefixes_serve() {
    let mut launch = resolved(LaunchHardware::default(), BackendDevice::Auto);
    launch.launcher = BackendLauncher::UnifiedServe;
    let args = launch_args(&config(), 34567, &launch).unwrap();
    assert_eq!(args[0], "serve");
    assert_eq!(flag(&args, "--model"), "model.gguf");
    assert_eq!(flag(&args, "--port"), "34567");
}

#[test]
fn default_hardware_uses_backend_auto_flags_without_a_device() {
    let args = launch_args(
        &config(),
        34567,
        &resolved(LaunchHardware::default(), BackendDevice::Auto),
    )
    .unwrap();

    assert!(!args.iter().any(|argument| argument == "--device"));
    assert_eq!(flag(&args, "--gpu-layers"), "auto");
    assert_eq!(flag(&args, "--flash-attn"), "auto");
    assert_eq!(
        args.iter()
            .filter(|argument| *argument == "--gpu-layers")
            .count(),
        1
    );
    assert_eq!(
        args.iter()
            .filter(|argument| *argument == "--flash-attn")
            .count(),
        1
    );

    assert_eq!(flag(&args, "--log-verbosity"), "4");
    assert_eq!(flag(&args, "--log-colors"), "off");
    assert!(args.iter().any(|argument| argument == "--no-log-prefix"));
    assert!(
        args.iter()
            .any(|argument| argument == "--no-log-timestamps")
    );
    assert!(!args.iter().any(|argument| argument == "--log-file"));

    // Model/transport flags remain independent of the hardware/logging choice.
    assert_eq!(flag(&args, "--model"), "model.gguf");
    assert_eq!(flag(&args, "--host"), "127.0.0.1");
    assert_eq!(flag(&args, "--port"), "34567");
    assert_eq!(flag(&args, "--ctx-size"), "8192");
    assert_eq!(flag(&args, "--parallel"), "1");
    assert_eq!(flag(&args, "--fit"), "on");
    assert_eq!(flag(&args, "--reasoning"), "off");
    assert!(!args.iter().any(|argument| argument == "--reasoning-budget"));
    for retained in ["--jinja", "--no-webui"] {
        assert!(args.iter().any(|argument| argument == retained));
    }
    assert!(
        !args.iter().any(|argument| argument == "--log-disable"),
        "the owned drain must be active when the child starts"
    );
}

#[test]
fn typed_hardware_emits_exact_offload_count_and_flash_state() {
    for (gpu_layers, expected) in [
        (None, "auto"),
        (Some(0), "0"),
        (Some(1), "1"),
        (Some(99), "99"),
        // The engine does not apply the parent's 999/99 sentinel policy or clamp counts.
        (Some(999), "999"),
        (Some(u32::MAX), "4294967295"),
    ] {
        let args = launch_args(
            &config(),
            1,
            &resolved(
                LaunchHardware {
                    gpu_layers,
                    ..LaunchHardware::default()
                },
                BackendDevice::Auto,
            ),
        )
        .unwrap();
        assert_eq!(flag(&args, "--gpu-layers"), expected);
    }

    for (state, expected) in [
        (FlashAttention::Auto, "auto"),
        (FlashAttention::On, "on"),
        (FlashAttention::Off, "off"),
    ] {
        let args = launch_args(
            &config(),
            1,
            &resolved(
                LaunchHardware {
                    gpu_layers: None,
                    flash_attention: state,
                },
                BackendDevice::Auto,
            ),
        )
        .unwrap();
        assert_eq!(flag(&args, "--flash-attn"), expected);
    }
}

#[test]
fn cpu_and_cuda_emit_explicit_requested_devices() {
    let cpu = resolved(
        LaunchHardware {
            gpu_layers: Some(24),
            flash_attention: FlashAttention::On,
        },
        BackendDevice::Cpu,
    );
    let args = launch_args(&config(), 1, &cpu).unwrap();
    assert_eq!(flag(&args, "--device"), "none");
    assert_eq!(flag(&args, "--gpu-layers"), "0");
    assert_eq!(flag(&args, "--flash-attn"), "off");
    assert_eq!(cpu.request.hardware.gpu_layers, Some(24));
    assert_eq!(cpu.request.hardware.flash_attention, FlashAttention::On);

    let cuda = resolved(
        LaunchHardware {
            gpu_layers: Some(12),
            flash_attention: FlashAttention::On,
        },
        BackendDevice::Cuda,
    );
    let args = launch_args(&config(), 1, &cuda).unwrap();
    assert_eq!(flag(&args, "--device"), "CUDA0");
    assert_eq!(flag(&args, "--gpu-layers"), "12");
    assert_eq!(flag(&args, "--flash-attn"), "on");
}

#[test]
fn dflash2_draft_args_are_optional_and_exact() {
    let base = launch_args(
        &config(),
        34567,
        &resolved(LaunchHardware::default(), BackendDevice::Auto),
    )
    .unwrap();
    let unchanged = launch_args_with_draft(
        &config(),
        34567,
        &resolved(LaunchHardware::default(), BackendDevice::Auto),
        None,
    )
    .unwrap();
    assert_eq!(unchanged, base);

    let draft = PathBuf::from("/models/LFM3-1.7B-DFlash2-Q8_0.gguf");
    let with_draft = launch_args_with_draft(
        &config(),
        34567,
        &resolved(LaunchHardware::default(), BackendDevice::Auto),
        Some(&draft),
    )
    .unwrap();
    assert_eq!(&with_draft[..base.len()], &base[..]);
    assert_eq!(
        &with_draft[base.len()..],
        &[
            "--spec-draft-model".to_owned(),
            draft.to_string_lossy().into_owned(),
            "--spec-type".to_owned(),
            "draft-dflash2".to_owned(),
            "--spec-draft-n-max".to_owned(),
            "15".to_owned(),
        ]
    );
    for args in [&unchanged, &base] {
        for absent in ["--spec-draft-model", "--spec-type", "--spec-draft-n-max"] {
            assert!(!args.iter().any(|argument| argument == absent));
        }
    }
    for only_once in [
        "--spec-draft-model",
        "--spec-type",
        "--spec-draft-n-max",
        "--spec-draft-ngl",
    ] {
        assert_eq!(
            with_draft
                .iter()
                .filter(|argument| *argument == only_once)
                .count(),
            if only_once == "--spec-draft-ngl" {
                0
            } else {
                1
            },
            "{only_once}"
        );
    }
    assert!(!with_draft.iter().any(|argument| argument == "--device"));
    assert_eq!(flag(&with_draft, "--gpu-layers"), "auto");
}

#[test]
fn sibling_dflash2_draft_requires_lfm3_help_support_and_an_existing_file() {
    let model = PathBuf::from("/models/StetLM-1.7B-UD-Q4_K_XL.gguf");
    let draft = PathBuf::from("/models/LFM3-1.7B-DFlash2-Q8_0.gguf");
    let help = "  --spec-draft-model, -md, --model-draft FNAME\n  --spec-type none,draft-dflash,draft-dspark,draft-dflash2\n  --spec-draft-n-max N\n";
    let exists = |candidate: &Path| candidate == draft;

    assert_eq!(
        sibling_dflash2_draft_with(&model, Some("lfm3"), help, exists),
        Some(draft.clone())
    );
    assert_eq!(
        sibling_dflash2_draft_with(&model, Some("llama"), help, exists),
        None
    );
    assert_eq!(
        sibling_dflash2_draft_with(&model, Some("lfm2"), help, exists),
        None
    );
    assert_eq!(sibling_dflash2_draft_with(&model, None, help, exists), None);

    let old_help = "  --spec-draft-model FNAME\n  --spec-type none,draft-dflash,draft-dspark\n  --spec-draft-n-max N\n";
    assert_eq!(
        sibling_dflash2_draft_with(&model, Some("lfm3"), old_help, exists),
        None
    );
    for missing in ["--spec-draft-model", "--spec-type", "--spec-draft-n-max"] {
        let trimmed = help.replace(missing, "--unrelated");
        assert_eq!(
            sibling_dflash2_draft_with(&model, Some("lfm3"), &trimmed, exists),
            None,
            "missing {missing}"
        );
    }
    assert_eq!(
        sibling_dflash2_draft_with(&model, Some("lfm3"), help, |_| false),
        None
    );
    assert_eq!(
        sibling_dflash2_draft_with(Path::new("/"), Some("lfm3"), help, |_| true),
        None
    );
}

#[test]
fn diagnostics_call_launch_hardware_requested_only() {
    let report = launch_hardware_report(LaunchHardware::default());
    assert_eq!(report["status"], "requested");
    assert_eq!(report["gpu_layers"], "auto");
    assert_eq!(report["flash_attention"], "auto");
    assert!(report.get("effective").is_none());
    assert!(report.get("effective_gpu_layers").is_none());

    let requested = requested_report(
        Sampling::default(),
        256,
        LaunchHardware {
            gpu_layers: Some(99),
            flash_attention: FlashAttention::On,
        },
    );
    assert_eq!(requested["output_tokens"], 256);
    assert_eq!(requested["launch_hardware"]["status"], "requested");
    assert_eq!(requested["launch_hardware"]["gpu_layers"], 99);
    assert_eq!(requested["launch_hardware"]["flash_attention"], "on");
    assert!(requested["launch_hardware"].get("effective").is_none());
}
