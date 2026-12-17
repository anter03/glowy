//! `glowy-hook` binary entry point.
//!
//! Security invariant: agent hooks (e.g. Antigravity user/workspace hooks) may
//! fail open on crashes, non-zero exits, invalid JSON, or timeouts. Therefore `main` catches all
//! errors and panics, writes a valid strict JSON fallback decision to `stdout`,
//! flushes it, and always exits with code `0`.

use glowy_hook::{
    append_debug_log, format_output, handle_payload_with_trace, handle_state_hook_with_trace,
    parse_args, read_bounded_stdin, resolve_log_file, AdapterKind, DebugLogContext, HookConfig,
};
use glowy_protocol::FallbackMode;
use std::io::{self, Write};
use std::panic;
use std::time::Instant;

fn main() {
    // Suppress default panic output so nothing corrupts stdout/stderr unexpectedly.
    panic::set_hook(Box::new(|_| {}));

    // Resolve the calling agent's output format up front with a non-panicking
    // sniff (`args_os` + lossy conversion), so even a panic fallback is
    // serialized in the format the agent expects.
    let raw_args_lossy: Vec<String> = std::env::args_os()
        .map(|a| a.to_string_lossy().into_owned())
        .collect();
    let fallback_adapter = AdapterKind::sniff_from_args(&raw_args_lossy);

    let output_json = panic::catch_unwind(run_hook).unwrap_or_else(|_| {
        let decision = FallbackMode::ForceAsk
            .to_decision("Glowy hook panicked unexpectedly; falling back safely");
        format_output(&decision, fallback_adapter)
    });

    let mut stdout = io::stdout().lock();
    let _ = writeln!(stdout, "{output_json}");
    let _ = stdout.flush();

    // Exit explicitly with 0 so any background console reader thread cannot
    // delay process termination after an internal timeout.
    std::process::exit(0);
}

fn run_hook() -> String {
    let started = Instant::now();
    let raw_args: Vec<String> = std::env::args().collect();

    let cfg = match parse_args(&raw_args) {
        Ok(cfg) => cfg,
        Err(err) => {
            let decision =
                FallbackMode::ForceAsk.to_decision(format!("Glowy hook invalid arguments: {err}"));
            let out = format_output(&decision, AdapterKind::sniff_from_args(&raw_args));
            if let Some(log_path) = resolve_log_file(&HookConfig::default()) {
                append_debug_log(
                    &log_path,
                    DebugLogContext {
                        event: "arg_error",
                        cli_args: &raw_args,
                        raw_stdin: "",
                        outcome: &format!("parse_args_err: {err}"),
                        stdout_json: &out,
                        elapsed: started.elapsed(),
                    },
                );
            }
            return out;
        }
    };

    let log_path = resolve_log_file(&cfg);
    let event_label = format!("{:?}", cfg.event);

    let raw_stdin = match read_bounded_stdin(io::stdin().lock()) {
        Ok(raw) => raw,
        Err(err) => {
            let out = if !cfg.event.is_gatekeeper() {
                cfg.adapter.ack_stdout(cfg.event).to_string()
            } else {
                let decision = cfg.fallback.to_decision(err.clone());
                format_output(&decision, cfg.adapter)
            };
            if let Some(ref path) = log_path {
                append_debug_log(
                    path,
                    DebugLogContext {
                        event: &event_label,
                        cli_args: &raw_args,
                        raw_stdin: "",
                        outcome: &format!("stdin_read_err: {err}"),
                        stdout_json: &out,
                        elapsed: started.elapsed(),
                    },
                );
            }
            return out;
        }
    };

    let (out, outcome) = if !cfg.event.is_gatekeeper() {
        handle_state_hook_with_trace(&raw_stdin, &cfg)
    } else {
        let (decision, trace) = handle_payload_with_trace(&raw_stdin, &cfg);
        (format_output(&decision, cfg.adapter), trace)
    };

    if let Some(ref path) = log_path {
        append_debug_log(
            path,
            DebugLogContext {
                event: &event_label,
                cli_args: &raw_args,
                raw_stdin: &raw_stdin,
                outcome: &outcome,
                stdout_json: &out,
                elapsed: started.elapsed(),
            },
        );
    }

    out
}
