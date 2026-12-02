//! IPC protocol types and sample encoding helpers shared between WhisperKey and the inference sidecar.

use std::io::{BufRead, Write};

use base64::engine::general_purpose::STANDARD;
use base64::Engine;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use thiserror::Error;

/// Errors produced when encoding, decoding, reading, or writing IPC protocol messages.
#[derive(Debug, Error)]
pub enum ProtocolError {
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
    #[error("JSON serialization error: {0}")]
    Json(#[from] serde_json::Error),
    #[error("invalid base64 sample payload: {0}")]
    Base64(#[from] base64::DecodeError),
    #[error("decoded sample byte length {0} is not a multiple of 4")]
    InvalidSampleByteLength(usize),
}

/// Commands sent from the WhisperKey host app to the inference sidecar.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Request {
    Load {
        model_path: String,
        #[serde(default)]
        language: Option<String>,
        #[serde(default)]
        initial_prompt: Option<String>,
    },
    Transcribe {
        id: u64,
        sample_rate: u32,
        samples_f32le_b64: String,
        is_final: bool,
    },
    Shutdown,
}

/// Responses sent from the inference sidecar to the WhisperKey host app.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Response {
    Ready {
        gpu: bool,
        model: String,
        load_ms: u64,
    },
    Transcript {
        id: u64,
        text: String,
        inference_ms: u64,
        #[serde(default)]
        is_final: bool,
    },
    Error {
        id: Option<u64>,
        message: String,
    },
}

/// Encode 32-bit float PCM samples as little-endian bytes wrapped in standard base64.
pub fn encode_samples(samples: &[f32]) -> String {
    let mut bytes = Vec::with_capacity(std::mem::size_of_val(samples));
    for &sample in samples {
        bytes.extend_from_slice(&sample.to_le_bytes());
    }
    STANDARD.encode(&bytes)
}

/// Decode standard base64 little-endian 32-bit float PCM samples.
pub fn decode_samples(encoded: &str) -> Result<Vec<f32>, ProtocolError> {
    let bytes = STANDARD.decode(encoded)?;
    let (chunks, remainder) = bytes.as_chunks::<4>();
    if !remainder.is_empty() {
        return Err(ProtocolError::InvalidSampleByteLength(bytes.len()));
    }
    Ok(chunks.iter().copied().map(f32::from_le_bytes).collect())
}

/// Serialize a protocol message as one JSON line followed by a newline and flush the writer.
pub fn write_message<W: Write, T: Serialize>(mut w: W, msg: &T) -> Result<(), ProtocolError> {
    let line = serde_json::to_string(msg)?;
    w.write_all(line.as_bytes())?;
    w.write_all(b"\n")?;
    w.flush()?;
    Ok(())
}

/// Read a single newline-delimited JSON protocol message, returning `Ok(None)` on clean EOF.
pub fn read_message<R: BufRead, T: DeserializeOwned>(mut r: R) -> Result<Option<T>, ProtocolError> {
    let mut line = String::new();
    let bytes_read = r.read_line(&mut line)?;
    if bytes_read == 0 {
        return Ok(None);
    }
    let trimmed = line.trim_end_matches(&['\r', '\n'][..]);
    let msg = serde_json::from_str(trimmed)?;
    Ok(Some(msg))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    #[test]
    fn request_load_round_trip_and_exact_tags() {
        let req = Request::Load {
            model_path: "C:\\models\\ggml-small.bin".to_string(),
            language: Some("es".to_string()),
            initial_prompt: Some("WhisperKey".to_string()),
        };

        let value = serde_json::to_value(&req).unwrap();
        assert_eq!(value["type"], "load");
        assert_eq!(value["model_path"], "C:\\models\\ggml-small.bin");
        assert_eq!(value["language"], "es");
        assert_eq!(value["initial_prompt"], "WhisperKey");

        let json = serde_json::to_string(&req).unwrap();
        let decoded: Request = serde_json::from_str(&json).unwrap();
        assert_eq!(decoded, req);

        // Optional fields default to None when omitted.
        let minimal: Request =
            serde_json::from_str(r#"{"type":"load","model_path":"m.bin"}"#).unwrap();
        assert_eq!(
            minimal,
            Request::Load {
                model_path: "m.bin".to_string(),
                language: None,
                initial_prompt: None,
            }
        );
    }

    #[test]
    fn request_transcribe_round_trip_and_exact_tags() {
        let req = Request::Transcribe {
            id: 42,
            sample_rate: 16_000,
            samples_f32le_b64: "AACAPw==".to_string(),
            is_final: true,
        };

        let value = serde_json::to_value(&req).unwrap();
        assert_eq!(value["type"], "transcribe");
        assert_eq!(value["id"], 42);
        assert_eq!(value["sample_rate"], 16_000);
        assert_eq!(value["samples_f32le_b64"], "AACAPw==");
        assert_eq!(value["is_final"], true);

        let json = serde_json::to_string(&req).unwrap();
        let decoded: Request = serde_json::from_str(&json).unwrap();
        assert_eq!(decoded, req);
    }

    #[test]
    fn request_shutdown_round_trip_and_exact_tag() {
        let req = Request::Shutdown;
        let value = serde_json::to_value(&req).unwrap();
        assert_eq!(value["type"], "shutdown");

        let json = serde_json::to_string(&req).unwrap();
        assert_eq!(json, r#"{"type":"shutdown"}"#);

        let decoded: Request = serde_json::from_str(r#"{"type":"shutdown"}"#).unwrap();
        assert_eq!(decoded, Request::Shutdown);
    }

    #[test]
    fn response_ready_round_trip_and_exact_tags() {
        let resp = Response::Ready {
            gpu: true,
            model: "ggml-small.bin".to_string(),
            load_ms: 512,
        };

        let value = serde_json::to_value(&resp).unwrap();
        assert_eq!(value["type"], "ready");
        assert_eq!(value["gpu"], true);
        assert_eq!(value["model"], "ggml-small.bin");
        assert_eq!(value["load_ms"], 512);

        let json = serde_json::to_string(&resp).unwrap();
        let decoded: Response = serde_json::from_str(&json).unwrap();
        assert_eq!(decoded, resp);
    }

    #[test]
    fn response_transcript_round_trip_and_exact_tags() {
        let resp = Response::Transcript {
            id: 99,
            text: "Hola mundo".to_string(),
            inference_ms: 85,
            is_final: true,
        };

        let value = serde_json::to_value(&resp).unwrap();
        assert_eq!(value["type"], "transcript");
        assert_eq!(value["id"], 99);
        assert_eq!(value["text"], "Hola mundo");
        assert_eq!(value["inference_ms"], 85);
        assert_eq!(value["is_final"], true);

        let json = serde_json::to_string(&resp).unwrap();
        let decoded: Response = serde_json::from_str(&json).unwrap();
        assert_eq!(decoded, resp);
    }

    #[test]
    fn response_transcript_legacy_json_defaults_is_final_false() {
        let decoded: Response =
            serde_json::from_str(r#"{"type":"transcript","id":99,"text":"Hola mundo","inference_ms":85}"#)
                .unwrap();
        assert_eq!(
            decoded,
            Response::Transcript {
                id: 99,
                text: "Hola mundo".to_string(),
                inference_ms: 85,
                is_final: false,
            }
        );
    }

    #[test]
    fn response_error_round_trip_with_some_and_none_id() {
        for id in [Some(7), None] {
            let resp = Response::Error {
                id,
                message: "boom".to_string(),
            };

            let value = serde_json::to_value(&resp).unwrap();
            assert_eq!(value["type"], "error");
            assert_eq!(value["message"], "boom");
            match id {
                Some(v) => assert_eq!(value["id"], v),
                None => assert!(value["id"].is_null()),
            }

            let json = serde_json::to_string(&resp).unwrap();
            let decoded: Response = serde_json::from_str(&json).unwrap();
            assert_eq!(decoded, resp);
        }
    }

    #[test]
    fn samples_round_trip_empty_odd_and_even() {
        let empty: Vec<f32> = Vec::new();
        let encoded_empty = encode_samples(&empty);
        assert_eq!(encoded_empty, "");
        assert_eq!(decode_samples(&encoded_empty).unwrap(), empty);

        let single = vec![0.5_f32];
        assert_eq!(decode_samples(&encode_samples(&single)).unwrap(), single);

        let odd = vec![-1.0_f32, 0.0_f32, 0.25_f32];
        assert_eq!(decode_samples(&encode_samples(&odd)).unwrap(), odd);

        let even = vec![-0.75_f32, -0.125_f32, 0.125_f32, 1.0_f32];
        assert_eq!(decode_samples(&encode_samples(&even)).unwrap(), even);
    }

    #[test]
    fn decode_malformed_base64_returns_error() {
        let err = decode_samples("!!!not-base64!!!").unwrap_err();
        assert!(matches!(err, ProtocolError::Base64(_)));
    }

    #[test]
    fn decode_non_multiple_of_four_bytes_returns_error() {
        // "AA==" -> 1 byte, "AAAA" -> 3 bytes, "AAAAAAA=" -> 5 bytes
        for (encoded, expected_len) in [("AA==", 1), ("AAAA", 3), ("AAAAAAA=", 5)] {
            let err = decode_samples(encoded).unwrap_err();
            assert!(
                matches!(err, ProtocolError::InvalidSampleByteLength(len) if len == expected_len),
                "unexpected error for {encoded}: {err:?}"
            );
        }
    }

    #[test]
    fn ndjson_write_and_read_round_trip_with_eof() {
        let mut buf = Vec::new();
        let m1 = Request::Load {
            model_path: "model.bin".to_string(),
            language: None,
            initial_prompt: None,
        };
        let m2 = Request::Shutdown;

        write_message(&mut buf, &m1).unwrap();
        write_message(&mut buf, &m2).unwrap();

        let text = String::from_utf8(buf.clone()).unwrap();
        assert_eq!(text.lines().count(), 2);
        assert!(text.ends_with('\n'));

        let mut cursor = Cursor::new(buf);
        assert_eq!(read_message::<_, Request>(&mut cursor).unwrap(), Some(m1));
        assert_eq!(read_message::<_, Request>(&mut cursor).unwrap(), Some(m2));
        assert_eq!(read_message::<_, Request>(&mut cursor).unwrap(), None);
    }
}
