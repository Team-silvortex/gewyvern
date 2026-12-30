//! Bounded read-only rules and local proposals. No product VM or daemon.
#![forbid(unsafe_code)]

mod desktop;
mod evaluation;
mod evidence;
mod harness;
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
    if command == "--harness-catalog" {
        return Some(harness::catalog());
    }
    if command == "--desktop-catalog" {
        return Some(desktop::catalog());
    }
    let command = command.to_str()?;
    // A 16 KiB rule may expand sixfold when escaped in JSON.
    let limit = match command {
        "desktop-plan-v1" => desktop::REQUEST_BYTES,
        "harness-v1" | "harness-card-v1" => 4096,
        "harness-preflight-v1" | "harness-execute-v1" => 8192,
        "check-v1" | "hub-check-v1" => 104 * 1024,
        _ => return None,
    };
    let mut input = Vec::new();
    io::stdin()
        .lock()
        .take(limit + 1)
        .read_to_end(&mut input)
        .ok()?;
    // Serde also accepts positional arrays for structs. Requests are named objects.
    if input.len() as u64 > limit || !input.trim_ascii_start().starts_with(b"{") {
        return None;
    }
    match command {
        "desktop-plan-v1" => serde_json::from_slice::<desktop::Request>(&input)
            .ok()?
            .plan(),
        "harness-card-v1" => serde_json::from_slice::<harness::planner::Card>(&input)
            .ok()?
            .describe(),
        "harness-preflight-v1" => serde_json::from_slice::<harness::planner::Preflight>(&input)
            .ok()?
            .check(),
        "harness-execute-v1" => serde_json::from_slice::<harness::planner::Execution>(&input)
            .ok()?
            .execute(),
        "harness-v1" => serde_json::from_slice::<harness::Request>(&input)
            .ok()?
            .visit(),
        "hub-check-v1" => serde_json::from_slice::<hub::Request>(&input).ok()?.check(),
        "check-v1" => serde_json::from_slice::<evidence::Request>(&input)
            .ok()?
            .check(),
        _ => None,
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
