//! NDJSON stdin/stdout protocol loop for the inference sidecar.

use std::io::{BufRead, Write};
use std::time::Instant;

use wk_protocol::{decode_samples, read_message, write_message, ProtocolError, Request, Response};

use crate::engine::{InferenceEngine, LoadConfig};

/// Read requests from `reader`, dispatch to `engine`, and write responses to `writer`.
pub fn run_loop<R: BufRead, W: Write, E: InferenceEngine>(
    mut reader: R,
    mut writer: W,
    engine: &mut E,
) -> Result<(), ProtocolError> {
    loop {
        let request = match read_message::<_, Request>(&mut reader) {
            Ok(Some(req)) => req,
            Ok(None) => {
                engine.unload();
                return Ok(());
            }
            Err(ProtocolError::Io(err)) => {
                engine.unload();
                return Err(ProtocolError::Io(err));
            }
            Err(err) => {
                write_message(
                    &mut writer,
                    &Response::Error {
                        id: None,
                        message: format!("malformed request: {err}"),
                    },
                )?;
                continue;
            }
        };

        match request {
            Request::Shutdown => {
                engine.unload();
                return Ok(());
            }
            Request::Load {
                model_path,
                language,
                initial_prompt,
            } => {
                let started = Instant::now();
                let resp = match engine.load(LoadConfig {
                    model_path,
                    language,
                    initial_prompt,
                }) {
                    Ok(info) => Response::Ready {
                        gpu: info.gpu,
                        model: info.model,
                        load_ms: started.elapsed().as_millis() as u64,
                    },
                    Err(message) => Response::Error { id: None, message },
                };
                write_message(&mut writer, &resp)?;
            }
            Request::Transcribe {
                id,
                sample_rate,
                samples_f32le_b64,
                is_final,
            } => {
                let samples = match decode_samples(&samples_f32le_b64) {
                    Ok(samples) => samples,
                    Err(err) => {
                        write_message(
                            &mut writer,
                            &Response::Error {
                                id: Some(id),
                                message: format!("failed to decode audio samples: {err}"),
                            },
                        )?;
                        continue;
                    }
                };

                let started = Instant::now();
                let resp = match engine.transcribe(&samples, sample_rate, is_final) {
                    Ok(text) => Response::Transcript {
                        id,
                        text,
                        inference_ms: started.elapsed().as_millis() as u64,
                        is_final,
                    },
                    Err(message) => Response::Error {
                        id: Some(id),
                        message,
                    },
                };
                write_message(&mut writer, &resp)?;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::io::Cursor;

    use wk_protocol::{encode_samples, read_message, write_message, Request, Response};

    use super::*;
    use crate::engine::{LoadConfig, LoadInfo};

    #[derive(Default)]
    struct FakeEngine {
        loaded: bool,
        load_calls: usize,
        transcribe_calls: usize,
        unloaded: bool,
        next_text: String,
    }

    impl FakeEngine {
        fn with_text(text: &str) -> Self {
            Self {
                next_text: text.to_string(),
                ..Self::default()
            }
        }
    }

    impl InferenceEngine for FakeEngine {
        fn load(&mut self, config: LoadConfig) -> Result<LoadInfo, String> {
            self.load_calls += 1;
            self.loaded = true;
            Ok(LoadInfo {
                gpu: true,
                model: config.model_path,
            })
        }

        fn transcribe(
            &mut self,
            _samples: &[f32],
            _sample_rate: u32,
            _is_final: bool,
        ) -> Result<String, String> {
            if !self.loaded {
                return Err("model not loaded".to_string());
            }
            self.transcribe_calls += 1;
            Ok(self.next_text.clone())
        }

        fn unload(&mut self) {
            self.loaded = false;
            self.unloaded = true;
        }
    }

    fn parse_responses(bytes: Vec<u8>) -> Vec<Response> {
        let mut cursor = Cursor::new(bytes);
        let mut out = Vec::new();
        while let Some(resp) = read_message::<_, Response>(&mut cursor).unwrap() {
            out.push(resp);
        }
        out
    }

    #[test]
    fn transcribe_before_load_returns_error_and_continues() {
        let mut input = Vec::new();
        write_message(
            &mut input,
            &Request::Transcribe {
                id: 1,
                sample_rate: 16_000,
                samples_f32le_b64: encode_samples(&[0.0, 0.25]),
                is_final: true,
            },
        )
        .unwrap();
        write_message(&mut input, &Request::Shutdown).unwrap();

        let mut output = Vec::new();
        let mut engine = FakeEngine::with_text("ok");
        run_loop(Cursor::new(input), &mut output, &mut engine).unwrap();

        let responses = parse_responses(output);
        assert_eq!(responses.len(), 1);
        match &responses[0] {
            Response::Error { id, message } => {
                assert_eq!(*id, Some(1));
                assert!(!message.is_empty());
            }
            other => panic!("expected error response, got {other:?}"),
        }
        assert!(engine.unloaded);
    }

    #[test]
    fn malformed_line_returns_error_and_loop_continues() {
        let mut input = b"{not valid json}\n".to_vec();
        write_message(
            &mut input,
            &Request::Load {
                model_path: "ggml-small.bin".to_string(),
                language: Some("en".to_string()),
                initial_prompt: None,
            },
        )
        .unwrap();
        write_message(
            &mut input,
            &Request::Transcribe {
                id: 2,
                sample_rate: 16_000,
                samples_f32le_b64: encode_samples(&[0.1, -0.1]),
                is_final: true,
            },
        )
        .unwrap();
        write_message(&mut input, &Request::Shutdown).unwrap();

        let mut output = Vec::new();
        let mut engine = FakeEngine::with_text("hello");
        run_loop(Cursor::new(input), &mut output, &mut engine).unwrap();

        let responses = parse_responses(output);
        assert_eq!(responses.len(), 3);
        assert!(matches!(
            &responses[0],
            Response::Error { id: None, message } if !message.is_empty()
        ));
        assert!(matches!(
            &responses[1],
            Response::Ready { gpu: true, model, .. } if model == "ggml-small.bin"
        ));
        assert!(matches!(
            &responses[2],
            Response::Transcript { id: 2, text, is_final: true, .. } if text == "hello"
        ));
    }

    #[test]
    fn malformed_base64_returns_error_and_loop_continues() {
        let mut input = Vec::new();
        write_message(
            &mut input,
            &Request::Load {
                model_path: "ggml-small.bin".to_string(),
                language: None,
                initial_prompt: None,
            },
        )
        .unwrap();
        write_message(
            &mut input,
            &Request::Transcribe {
                id: 2,
                sample_rate: 16_000,
                samples_f32le_b64: "!!!not-base64!!!".to_string(),
                is_final: false,
            },
        )
        .unwrap();
        write_message(
            &mut input,
            &Request::Transcribe {
                id: 3,
                sample_rate: 16_000,
                samples_f32le_b64: encode_samples(&[0.5]),
                is_final: true,
            },
        )
        .unwrap();
        write_message(&mut input, &Request::Shutdown).unwrap();

        let mut output = Vec::new();
        let mut engine = FakeEngine::with_text("recovered");
        run_loop(Cursor::new(input), &mut output, &mut engine).unwrap();

        let responses = parse_responses(output);
        assert_eq!(responses.len(), 3);
        assert!(matches!(&responses[0], Response::Ready { .. }));
        assert!(matches!(
            &responses[1],
            Response::Error { id: Some(2), message } if !message.is_empty()
        ));
        assert!(matches!(
            &responses[2],
            Response::Transcript { id: 3, text, is_final: true, .. } if text == "recovered"
        ));
    }

    #[test]
    fn load_reuses_engine_across_transcriptions_and_shutdown_unloads() {
        let mut input = Vec::new();
        write_message(
            &mut input,
            &Request::Load {
                model_path: "ggml-large-v3-turbo.bin".to_string(),
                language: Some("es".to_string()),
                initial_prompt: Some("WhisperKey".to_string()),
            },
        )
        .unwrap();
        write_message(
            &mut input,
            &Request::Transcribe {
                id: 10,
                sample_rate: 16_000,
                samples_f32le_b64: encode_samples(&[0.0, 0.1, 0.2]),
                is_final: false,
            },
        )
        .unwrap();
        write_message(
            &mut input,
            &Request::Transcribe {
                id: 11,
                sample_rate: 16_000,
                samples_f32le_b64: encode_samples(&[0.3, 0.4]),
                is_final: true,
            },
        )
        .unwrap();
        write_message(&mut input, &Request::Shutdown).unwrap();

        let mut output = Vec::new();
        let mut engine = FakeEngine::with_text("transcribed");
        run_loop(Cursor::new(input), &mut output, &mut engine).unwrap();

        assert_eq!(engine.load_calls, 1);
        assert_eq!(engine.transcribe_calls, 2);
        assert!(engine.unloaded);

        let responses = parse_responses(output);
        assert_eq!(responses.len(), 3);
        assert!(matches!(&responses[0], Response::Ready { .. }));
        assert!(matches!(
            &responses[1],
            Response::Transcript { id: 10, text, is_final: false, .. } if text == "transcribed"
        ));
        assert!(matches!(
            &responses[2],
            Response::Transcript { id: 11, text, is_final: true, .. } if text == "transcribed"
        ));
    }

    #[test]
    fn stdin_eof_unloads_and_exits_cleanly() {
        let mut input = Vec::new();
        write_message(
            &mut input,
            &Request::Load {
                model_path: "ggml-small.bin".to_string(),
                language: None,
                initial_prompt: None,
            },
        )
        .unwrap();

        let mut output = Vec::new();
        let mut engine = FakeEngine::default();
        run_loop(Cursor::new(input), &mut output, &mut engine).unwrap();

        assert!(engine.unloaded);
        let responses = parse_responses(output);
        assert_eq!(responses.len(), 1);
        assert!(matches!(&responses[0], Response::Ready { .. }));
    }
}
