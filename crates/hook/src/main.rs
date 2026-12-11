//! `glowy-hook` binary entry point.
//!
//! Security invariant: Antigravity user/workspace hooks fail open on crashes,
//! non-zero exits, invalid JSON, or timeouts. Therefore `main` catches all
//! errors and panics, writes a valid strict JSON fallback decision to `stdout`,
//! flushes it, and always exits with code `0`.

use glowy_adapter_antigravity::HookEvent;
use glowy_hook::{
    format_output, handle_payload, handle_state_hook, parse_args, read_bounded_stdin, AdapterKind,
};
use glowy_protocol::FallbackMode;
use std::io::{self, Write};
use std::panic;

fn main() {
    // Suppress default panic output so nothing corrupts stdout/stderr unexpectedly.
    panic::set_hook(Box::new(|_| {}));

    let output_json = panic::catch_unwind(run_hook).unwrap_or_else(|_| {
        let decision = FallbackMode::ForceAsk
            .to_decision("Glowy hook panicked unexpectedly; falling back safely");
        format_output(&decision, AdapterKind::Antigravity)
    });

    let mut stdout = io::stdout().lock();
    let _ = writeln!(stdout, "{output_json}");
    let _ = stdout.flush();

    // Exit explicitly with 0 so any background console reader thread cannot
    // delay process termination after an internal timeout.
    std::process::exit(0);
}

fn run_hook() -> String {
    let cfg = match parse_args(std::env::args()) {
        Ok(cfg) => cfg,
        Err(err) => {
            let decision =
                FallbackMode::ForceAsk.to_decision(format!("Glowy hook invalid arguments: {err}"));
            return format_output(&decision, AdapterKind::Antigravity);
        }
    };

    let raw_stdin = match read_bounded_stdin(io::stdin().lock()) {
        Ok(raw) => raw,
        Err(err) => {
            if cfg.event != HookEvent::PreToolUse {
                return cfg.event.ack_stdout().to_string();
            }
            let decision = cfg.fallback.to_decision(err);
            return format_output(&decision, cfg.adapter);
        }
    };

    if cfg.event != HookEvent::PreToolUse {
        return handle_state_hook(&raw_stdin, &cfg);
    }

    let decision = handle_payload(&raw_stdin, &cfg);
    format_output(&decision, cfg.adapter)
}
