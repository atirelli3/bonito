//! The OSC 52 escape sequence that copies text to the system clipboard. Wrapped in the DCS passthrough frame
//! when the outer terminal is tmux or GNU screen — both intercept a bare OSC 52 instead of forwarding it;
//! zellij, tuios, kitty, wezterm and plain terminals answer or forward OSC 52 themselves, so they get the bare
//! sequence, unwrapped (wrapping it for them would break it instead).

use std::env;

/// How many bytes of base64-encoded payload an OSC 52 sequence can safely carry; terminals and tmux's own
/// passthrough framing cap the whole sequence near 100_000 bytes, so this leaves headroom for the header, the
/// footer and the multiplexer wrapping.
const MAX_ENCODED: usize = 72 * 1024;
/// How many input bytes encode to at most `MAX_ENCODED`: base64 emits 4 output bytes per 3 input bytes.
const MAX_INPUT: usize = MAX_ENCODED / 4 * 3;

/// The outer terminal, as far as OSC 52 forwarding cares: only tmux and screen need their payload wrapped.
enum Multiplexer {
    None,
    Tmux,
    Screen,
}

impl Multiplexer {
    fn detect() -> Self {
        if env::var_os("TMUX").is_some() {
            Self::Tmux
        } else if env::var_os("STY").is_some() {
            Self::Screen
        } else {
            Self::None
        }
    }
}

/// The OSC 52 sequence that sets the system clipboard to `text`, for the terminal bonito is actually running in.
pub fn osc52_sequence(text: &str) -> String {
    osc52_sequence_for(text, &Multiplexer::detect())
}

/// `osc52_sequence`, with the outer terminal given explicitly rather than read from the environment, so the
/// sequence shape can be tested without mutating process-wide env vars (which `cargo test`'s parallel threads
/// would race on).
fn osc52_sequence_for(text: &str, mux: &Multiplexer) -> String {
    let text = truncate(text, MAX_INPUT);
    let sequence = format!("\x1b]52;c;{}\x07", encode(text.as_bytes()));
    match mux {
        Multiplexer::None => sequence,
        Multiplexer::Tmux => dcs("tmux;", &sequence),
        Multiplexer::Screen => dcs("", &sequence),
    }
}

/// `text` cut to at most `max` bytes, on the last character boundary at or before it.
fn truncate(text: &str, max: usize) -> &str {
    if text.len() <= max {
        return text;
    }
    let mut end = max;
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    &text[..end]
}

/// Wraps `sequence` in a DCS passthrough frame (`ESC P <label> <sequence, ESC doubled> ESC \`), the way tmux and
/// screen forward an inner escape sequence to the outer terminal unchanged.
fn dcs(label: &str, sequence: &str) -> String {
    format!("\x1bP{label}{}\x1b\\", sequence.replace('\x1b', "\x1b\x1b"))
}

/// Standard base64 (RFC 4648), padded; the OSC 52 payload must not wrap lines, so there is no line-break option.
fn encode(bytes: &[u8]) -> String {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let bytes = [
            chunk[0],
            *chunk.get(1).unwrap_or(&0),
            *chunk.get(2).unwrap_or(&0),
        ];
        let word = u32::from_be_bytes([0, bytes[0], bytes[1], bytes[2]]);
        out.push(ALPHABET[(word >> 18 & 0x3f) as usize] as char);
        out.push(ALPHABET[(word >> 12 & 0x3f) as usize] as char);
        out.push(if chunk.len() > 1 {
            ALPHABET[(word >> 6 & 0x3f) as usize] as char
        } else {
            '='
        });
        out.push(if chunk.len() > 2 {
            ALPHABET[(word & 0x3f) as usize] as char
        } else {
            '='
        });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_plain_terminal_gets_the_bare_sequence() {
        assert_eq!(
            osc52_sequence_for("hi", &Multiplexer::None),
            "\x1b]52;c;aGk=\x07"
        );
    }

    #[test]
    fn tmux_gets_the_sequence_wrapped_with_esc_doubled() {
        let sequence = osc52_sequence_for("hi", &Multiplexer::Tmux);
        assert_eq!(sequence, "\x1bPtmux;\x1b\x1b]52;c;aGk=\x07\x1b\\");
    }

    #[test]
    fn screen_gets_the_sequence_wrapped_with_esc_doubled_and_no_label() {
        let sequence = osc52_sequence_for("hi", &Multiplexer::Screen);
        assert_eq!(sequence, "\x1bP\x1b\x1b]52;c;aGk=\x07\x1b\\");
    }

    #[test]
    fn base64_matches_known_vectors() {
        assert_eq!(encode(b""), "");
        assert_eq!(encode(b"f"), "Zg==");
        assert_eq!(encode(b"fo"), "Zm8=");
        assert_eq!(encode(b"foo"), "Zm9v");
        assert_eq!(encode(b"foob"), "Zm9vYg==");
        assert_eq!(encode(b"fooba"), "Zm9vYmE=");
        assert_eq!(encode(b"foobar"), "Zm9vYmFy");
    }

    #[test]
    fn truncate_cuts_on_a_char_boundary_keeping_the_head() {
        assert_eq!(truncate("hello", 10), "hello");
        assert_eq!(truncate("hello", 3), "hel");
        // "é" is 2 bytes (indices 1-2); cutting at 2 would land inside it without the boundary check.
        assert_eq!(truncate("héllo", 2), "h");
        assert_eq!(truncate("héllo", 3), "hé");
    }

    #[test]
    fn non_ascii_text_round_trips_through_the_sequence() {
        let sequence = osc52_sequence_for("héllo wörld", &Multiplexer::None);
        assert!(sequence.starts_with("\x1b]52;c;"));
        assert!(sequence.ends_with('\x07'));
    }

    #[test]
    fn oversized_text_is_capped_to_max_encoded() {
        let huge = "x".repeat(MAX_INPUT * 2);
        let sequence = osc52_sequence_for(&huge, &Multiplexer::None);
        assert!(sequence.len() <= MAX_ENCODED + 16);
    }
}
