//! One bounded, read-only rule against one projection. No product VM or daemon.
#![forbid(unsafe_code)]

mod evaluation;
mod evidence;
mod hub;

use std::io::{self, Read};
use std::process::ExitCode;

fn run() -> Option<serde_json::Value> {
    let mut args = std::env::args_os().skip(1);
    let command = args.next()?;
    if args.next().is_some() {
        return None;
    }
    if command == "--catalog" {
        return Some(evidence::catalog());
    }
    if command == "--hub-catalog" {
        return hub::catalog();
    }
    if command != "check-v1" && command != "hub-check-v1" {
        return None;
    }
    // A 16 KiB rule may expand sixfold when escaped in JSON.
    const LIMIT: u64 = 104 * 1024;
    let mut input = Vec::new();
    io::stdin()
        .lock()
        .take(LIMIT + 1)
        .read_to_end(&mut input)
        .ok()?;
    // Serde also accepts positional arrays for structs. Both requests are named objects.
    if input.len() as u64 > LIMIT || !input.trim_ascii_start().starts_with(b"{") {
        return None;
    }
    if command == "hub-check-v1" {
        serde_json::from_slice::<hub::Request>(&input).ok()?.check()
    } else {
        serde_json::from_slice::<evidence::Request>(&input)
            .ok()?
            .check()
    }
}

fn main() -> ExitCode {
    match run() {
        Some(report) if serde_json::to_writer(io::stdout().lock(), &report).is_ok() => {
            ExitCode::SUCCESS
        }
        _ => ExitCode::FAILURE,
    }
}
