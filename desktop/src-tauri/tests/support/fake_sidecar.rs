//! Minimal fake inference sidecar used by integration tests.

use std::io::{self, BufRead, Write};
use std::path::PathBuf;
use std::thread;
use std::time::Duration;

fn extract_u64_field(line: &str, key: &str) -> Option<u64> {
    let needle = format!("\"{key}\":");
    let start = line.find(&needle)? + needle.len();
    let rest = line[start..].trim_start();
    let digits: String = rest.chars().take_while(|c| c.is_ascii_digit()).collect();
    digits.parse().ok()
}

fn extract_bool_field(line: &str, key: &str) -> Option<bool> {
    let needle = format!("\"{key}\":");
    let start = line.find(&needle)? + needle.len();
    let rest = line[start..].trim_start();
    if rest.starts_with("true") {
        Some(true)
    } else if rest.starts_with("false") {
        Some(false)
    } else {
        None
    }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mode = args
        .iter()
        .find_map(|arg| arg.strip_prefix("--mode=").map(str::to_string))
        .unwrap_or_else(|| "normal".to_string());
    let gpu = args
        .iter()
        .find_map(|arg| arg.strip_prefix("--gpu="))
        .map(|val| !val.eq_ignore_ascii_case("false"))
        .unwrap_or(true);
    let tag = args
        .iter()
        .find_map(|arg| arg.strip_prefix("--tag=").map(str::to_string));
    let marker = args
        .iter()
        .find_map(|arg| arg.strip_prefix("--marker=").map(PathBuf::from));

    if let Some(label) = tag {
        eprintln!("fake_sidecar tag={label}");
    }

    let stdin = io::stdin();
    let mut stdout = io::stdout();

    if mode == "slow-load" {
        eprintln!("fake_sidecar slow-load started");
        thread::sleep(Duration::from_secs(60));
        return;
    }

    for line_res in stdin.lock().lines() {
        let Ok(line) = line_res else {
            break;
        };

        if line.contains("\"type\":\"load\"") {
            if mode == "crash" {
                eprintln!("fake_sidecar simulated crash on load");
                std::process::exit(42);
            }
            if mode == "crash-on-transcribe-then-crash-load" {
                if let Some(ref path) = marker {
                    if path.exists() {
                        eprintln!("fake_sidecar simulated crash on load");
                        std::process::exit(42);
                    }
                    let _ = std::fs::write(path, b"1");
                }
            }
            if mode == "load-error" {
                let _ = writeln!(
                    stdout,
                    "{{\"type\":\"error\",\"id\":null,\"message\":\"simulated cuda load error\"}}"
                );
                let _ = stdout.flush();
                continue;
            }

            let model = if mode == "hang" {
                "hang-model"
            } else {
                "fake-model"
            };
            let _ = writeln!(
                stdout,
                "{{\"type\":\"ready\",\"gpu\":{gpu},\"model\":\"{model}\",\"load_ms\":1}}"
            );
            let _ = stdout.flush();
            eprintln!("fake_sidecar ready in mode={mode}");

            if mode == "hang" {
                // Sleep ignoring stdin EOF so only OS kill or Job Object close can stop it.
                thread::sleep(Duration::from_secs(60));
                return;
            }
        } else if line.contains("\"type\":\"transcribe\"") {
            if mode == "crash-on-transcribe" || mode == "crash-on-transcribe-then-crash-load" {
                eprintln!("fake_sidecar simulated crash on transcribe");
                std::process::exit(42);
            }
            let id = extract_u64_field(&line, "id").unwrap_or(0);
            if mode == "transcribe-error" {
                let _ = writeln!(
                    stdout,
                    "{{\"type\":\"error\",\"id\":{id},\"message\":\"simulated transcribe failure\"}}"
                );
                let _ = stdout.flush();
                continue;
            }
            let is_final = extract_bool_field(&line, "is_final").unwrap_or(false);
            let text = if line.contains("\"samples_f32le_b64\":\"\"") {
                ""
            } else {
                "hello from fake"
            };
            let _ = writeln!(
                stdout,
                "{{\"type\":\"transcript\",\"id\":{id},\"text\":\"{text}\",\"inference_ms\":2,\"is_final\":{is_final}}}"
            );
            let _ = stdout.flush();
        } else if line.contains("\"type\":\"shutdown\"") {
            break;
        }
    }
}
