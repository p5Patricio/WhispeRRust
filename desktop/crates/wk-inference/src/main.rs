//! WhisperKey CUDA inference sidecar binary.

mod engine;
mod logging;
mod protocol_loop;
mod selftest;

use std::io::{self, BufReader};
use std::process::ExitCode;

use engine::{InferenceEngine, WhisperEngine};

fn main() -> ExitCode {
    logging::init();

    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.as_slice() {
        [] => {
            let stdin = io::stdin();
            let stdout = io::stdout();
            let reader = BufReader::new(stdin.lock());
            let writer = stdout.lock();
            let mut engine = WhisperEngine::new();
            let result = protocol_loop::run_loop(reader, writer, &mut engine);
            engine.unload();

            match result {
                Ok(()) => ExitCode::SUCCESS,
                Err(err) => {
                    eprintln!("wk-inference fatal I/O error: {err}");
                    ExitCode::from(1)
                }
            }
        }
        [flag, model_path, wav_path] if flag == "--selftest" => {
            match selftest::run(model_path, wav_path) {
                Ok(()) => ExitCode::SUCCESS,
                Err(err) => {
                    eprintln!("wk-inference selftest failed: {err}");
                    ExitCode::from(1)
                }
            }
        }
        _ => {
            eprintln!("usage: wk-inference [--selftest <model_path> <wav_16k_mono>]");
            ExitCode::from(2)
        }
    }
}
