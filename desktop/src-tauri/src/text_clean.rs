//! Transcription text cleanup and multi-part joining, matching Python WhisperKey.

const NONSPEECH_KEYWORDS: &[&str] = &[
    "blank_audio",
    "inaudible",
    "music",
    "musica",
    "música",
    "applause",
    "aplausos",
    "silence",
    "silencio",
    "sound",
    "sonido",
    "laughter",
    "risas",
    "noise",
    "ruido",
    "beep",
    "cough",
    "tos",
    "clears throat",
];

fn strip_nonspeech(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut i = 0usize;

    while i < raw.len() {
        let rest = &raw[i..];
        let Some(ch) = rest.chars().next() else {
            break;
        };

        if ch == '[' || ch == '(' {
            let after_open = &raw[i + 1..];
            if let Some(rel_close) = after_open.find([']', ')']) {
                let inner = &after_open[..rel_close];
                let inner_lower = inner.trim_start().to_lowercase();
                if NONSPEECH_KEYWORDS
                    .iter()
                    .any(|kw| inner_lower.starts_with(kw))
                {
                    i = i + 1 + rel_close + 1;
                    continue;
                }
            }
        }

        out.push(ch);
        i += ch.len_utf8();
    }

    out
}

fn is_bracket_token(stripped: &str) -> bool {
    let bytes = stripped.as_bytes();
    if bytes.len() < 3 {
        return false;
    }
    let first = bytes[0];
    let last = bytes[bytes.len() - 1];
    if !((first == b'[' || first == b'(') && (last == b']' || last == b')')) {
        return false;
    }
    let inner = &bytes[1..bytes.len() - 1];
    if !inner[0].is_ascii_uppercase() {
        return false;
    }
    inner[1..]
        .iter()
        .all(|&b| b.is_ascii_uppercase() || b.is_ascii_digit() || b == b'_' || b == b' ')
}

fn touching_whitespace(left: &str, right: &str) -> bool {
    left.chars().next_back().is_some_and(char::is_whitespace)
        || right.chars().next().is_some_and(char::is_whitespace)
}

fn collapse_horizontal_whitespace(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut in_space = false;
    for ch in input.chars() {
        if ch.is_whitespace() {
            if !in_space {
                out.push(' ');
                in_space = true;
            }
        } else {
            out.push(ch);
            in_space = false;
        }
    }
    out
}

/// Cleans Whisper transcription output by stripping non-speech markers and collapsing whitespace.
///
/// Mirrors Python `whisperkey/transcription.py:clean_transcription`: line breaks inside a
/// subword split are concatenated without inventing spaces unless a non-speech marker line
/// was dropped between them.
pub fn clean_transcription(text: &str) -> String {
    let normalized = text.replace('\r', "");
    let mut out = String::new();
    let mut dropped_between = false;

    for raw in normalized.split('\n') {
        let segment = strip_nonspeech(raw);
        let stripped = segment.trim();
        if stripped.is_empty() || is_bracket_token(stripped) {
            dropped_between = true;
            continue;
        }

        if !out.is_empty() && dropped_between && !touching_whitespace(&out, &segment) {
            out.push(' ');
        }
        out.push_str(&segment);
        dropped_between = false;
    }

    collapse_horizontal_whitespace(&out).trim().to_string()
}

fn strip_join_ellipsis(text: &str) -> &str {
    let mut s = text.trim();
    loop {
        if let Some(prefix) = s.strip_suffix("...") {
            s = prefix.trim_end();
        } else if let Some(prefix) = s.strip_suffix('…') {
            s = prefix.trim_end();
        } else {
            break;
        }
    }
    s
}

/// Joins cleaned transcript parts in order, stripping split-point ellipses (`...` / `…`) on non-final parts.
pub fn join_cleaned_parts(parts: &[String]) -> String {
    let non_empty: Vec<&str> = parts
        .iter()
        .map(|p| p.trim())
        .filter(|p| !p.is_empty())
        .collect();
    if non_empty.is_empty() {
        return String::new();
    }

    let last_idx = non_empty.len() - 1;
    let mut joined = Vec::with_capacity(non_empty.len());
    for (idx, &part) in non_empty.iter().enumerate() {
        let piece = if idx < last_idx {
            strip_join_ellipsis(part)
        } else {
            part
        };
        if !piece.is_empty() {
            joined.push(piece);
        }
    }
    joined.join(" ").trim().to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clean_transcription_strips_nonspeech_markers_case_insensitively() {
        let cases = [
            ("[BLANK_AUDIO]", ""),
            ("(música)", ""),
            ("(musica)", ""),
            ("(Música de fondo)", ""),
            ("(MÚSICA)", ""),
            ("(applause)", ""),
            ("(aplausos)", ""),
            ("(silence)", ""),
            ("(silencio)", ""),
            ("(sound)", ""),
            ("(sonido)", ""),
            ("(laughter)", ""),
            ("(risas)", ""),
            ("(noise)", ""),
            ("(ruido)", ""),
            ("(beep)", ""),
            ("(cough)", ""),
            ("(tos)", ""),
            ("(clears throat)", ""),
            ("[inaudible]", ""),
            ("Hola [BLANK_AUDIO] mundo", "Hola mundo"),
            ("Hello (Applause) world!", "Hello world!"),
        ];

        for (input, expected) in cases {
            assert_eq!(clean_transcription(input), expected, "input: {input:?}");
        }
    }

    #[test]
    fn clean_transcription_drops_all_caps_bracket_tokens_and_keeps_normal_parens() {
        assert_eq!(clean_transcription("[SPEAKING_SPANISH]"), "");
        assert_eq!(clean_transcription("(STATIC_2)"), "");
        assert_eq!(
            clean_transcription("Check (see docs) now"),
            "Check (see docs) now"
        );
    }

    #[test]
    fn clean_transcription_preserves_midword_newline_joins_and_separates_dropped_markers() {
        assert_eq!(clean_transcription("dedic\nación"), "dedicación");
        assert_eq!(
            clean_transcription("hola\n[BLANK_AUDIO]\nmundo"),
            "hola mundo"
        );
        assert_eq!(
            clean_transcription("  uno   dos\t\ttres  "),
            "uno dos tres"
        );
    }

    #[test]
    fn join_cleaned_parts_removes_trailing_ellipses_at_join_points() {
        assert_eq!(
            join_cleaned_parts(&["Hola...".to_string(), "mundo".to_string()]),
            "Hola mundo"
        );
        assert_eq!(
            join_cleaned_parts(&[
                "Uno…".to_string(),
                "dos...".to_string(),
                "tres...".to_string(),
            ]),
            "Uno dos tres..."
        );
        assert_eq!(
            join_cleaned_parts(&["...".to_string(), "mundo".to_string()]),
            "mundo"
        );
        assert_eq!(
            join_cleaned_parts(&["Hola ...".to_string(), "mundo".to_string()]),
            "Hola mundo"
        );
    }
}
