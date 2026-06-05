//! Terminal-output sanitization.
//!
//! Tapped agents emit ANSI-decorated text that may carry secret-shaped values.
//! Before an event reaches the bus the tap strips escape sequences ([`strip_ansi`])
//! then masks secret-shaped substrings ([`redact_secrets`]) so the stored and
//! streamed line is plain, reviewable, credential-free text.

/// Remove ANSI/VT escape sequences and stray control bytes from `line`.
///
/// Handles the common cases: CSI sequences (`ESC [ … final`), single-character
/// escapes (`ESC <byte>`), and OSC strings (`ESC ] … BEL`/`ESC \`). Remaining
/// C0 control characters (other than tab) are dropped.
pub fn strip_ansi(line: &str) -> String {
    let mut out = String::with_capacity(line.len());
    let mut chars = line.chars().peekable();
    while let Some(c) = chars.next() {
        if c != '\u{1b}' {
            // Drop bare control characters; keep tabs and printable text.
            if c == '\t' || !c.is_control() {
                out.push(c);
            }
            continue;
        }
        match chars.next() {
            Some('[') => {
                // CSI: consume until a final byte in the range @-~.
                for next in chars.by_ref() {
                    if ('@'..='~').contains(&next) {
                        break;
                    }
                }
            }
            Some(']') => {
                // OSC: consume until BEL or ESC \ (string terminator).
                while let Some(next) = chars.next() {
                    if next == '\u{7}' {
                        break;
                    }
                    if next == '\u{1b}' {
                        chars.next_if_eq(&'\\');
                        break;
                    }
                }
            }
            // Any other escape: drop the single following byte.
            _ => {}
        }
    }
    out
}

/// The marker substituted in place of a detected secret-shaped value.
pub const REDACTION_MARKER: &str = "[redacted-secret]";

/// Mask secret-shaped substrings out of `line`, returning the cleaned text.
///
/// Conservative by design — it only rewrites well-known shapes so ordinary
/// terminal output is left intact:
/// - `Bearer <token>` authorization values,
/// - `token=<value>` / `api_key=<value>` style assignments,
/// - long opaque high-entropy alphanumeric runs (32+ chars).
pub fn redact_secrets(line: &str) -> String {
    let mut out = String::with_capacity(line.len());
    for (idx, token) in line.split_inclusive(char::is_whitespace).enumerate() {
        let trailing_ws = token
            .chars()
            .rev()
            .take_while(|c| c.is_whitespace())
            .count();
        let core = &token[..token.len() - trailing_ws];
        let ws = &token[token.len() - trailing_ws..];

        // `Bearer <token>` spans two whitespace-separated words.
        if idx > 0 && out.trim_end().to_ascii_lowercase().ends_with("bearer") {
            let trimmed = out.trim_end().len();
            out.truncate(trimmed);
            out.push(' ');
            out.push_str(REDACTION_MARKER);
            out.push_str(ws);
            continue;
        }

        out.push_str(&redact_word(core));
        out.push_str(ws);
    }
    out
}

fn redact_word(word: &str) -> String {
    if let Some((key, value)) = word.split_once('=') {
        if is_secret_key(key) && !value.is_empty() {
            return format!("{key}={REDACTION_MARKER}");
        }
    }
    if looks_like_opaque_secret(word) {
        return REDACTION_MARKER.to_string();
    }
    word.to_string()
}

fn is_secret_key(key: &str) -> bool {
    let key = key.trim().to_ascii_lowercase();
    matches!(
        key.as_str(),
        "token"
            | "api_key"
            | "apikey"
            | "secret"
            | "password"
            | "authorization"
            | "access_token"
            | "refresh_token"
    )
}

fn looks_like_opaque_secret(word: &str) -> bool {
    let core = word.trim_matches(|c: char| !c.is_ascii_alphanumeric() && c != '_' && c != '-');
    if core.len() < 32 {
        return false;
    }
    let mut has_alpha = false;
    let mut has_digit = false;
    for c in core.chars() {
        match c {
            'a'..='z' | 'A'..='Z' => has_alpha = true,
            '0'..='9' => has_digit = true,
            '_' | '-' => {}
            _ => return false,
        }
    }
    has_alpha && has_digit
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strips_color_codes() {
        let input = "\u{1b}[31merror\u{1b}[0m: boom";
        assert_eq!(strip_ansi(input), "error: boom");
    }

    #[test]
    fn strips_cursor_moves_and_osc_titles() {
        let input = "\u{1b}[2K\u{1b}]0;my title\u{7}done";
        assert_eq!(strip_ansi(input), "done");
    }

    #[test]
    fn keeps_plain_text_and_tabs() {
        assert_eq!(strip_ansi("plain\ttext"), "plain\ttext");
    }

    #[test]
    fn drops_bare_control_bytes() {
        assert_eq!(strip_ansi("a\u{7}b\rc"), "abc");
    }

    #[test]
    fn redacts_bearer_and_keyed_secrets() {
        assert_eq!(
            redact_secrets("call with Bearer abc123tokenvalue please"),
            "call with Bearer [redacted-secret] please"
        );
        assert_eq!(
            redact_secrets("set token=xyz now"),
            "set token=[redacted-secret] now"
        );
    }

    #[test]
    fn redacts_long_opaque_token_but_keeps_words() {
        // Built at runtime so no credential-shaped literal sits in source.
        let opaque = format!("{}{}{}", "qz7", "x".repeat(28), "4k");
        assert_eq!(
            redact_secrets(&format!("key {opaque} end")),
            "key [redacted-secret] end"
        );
        let speech = "jankurai run the audit on jeryu and jmcp now please";
        assert_eq!(redact_secrets(speech), speech);
    }
}
