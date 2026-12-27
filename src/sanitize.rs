//! TTY-output sanitization to prevent terminal escape injection via filenames.

#[cfg(unix)]
use std::borrow::Cow;
use std::fmt::{Display, Formatter, Write};

/// True for any char that is neither printable nor permitted whitespace (only HT).
/// Covers C0/C1/DEL, bidi overrides, zero-width and format chars, and tag chars.
#[inline]
fn needs_escape(c: char) -> bool {
    if c == '\t' {
        return false;
    }
    c.is_control()
        || matches!(c,
            '\u{00AD}'                  // soft hyphen (invisible)
            | '\u{180E}'                // Mongolian vowel separator
            | '\u{200B}'..='\u{200F}'   // zero-width + LRM/RLM
            | '\u{2028}'..='\u{2029}'   // line + paragraph separators
            | '\u{202A}'..='\u{202E}'   // bidi embedding/override
            | '\u{2060}'..='\u{206F}'   // word joiner, invisibles, deprecated formats
            | '\u{FEFF}'                // BOM / zero-width no-break space
            | '\u{FFF9}'..='\u{FFFB}'   // interlinear annotation
            | '\u{E0000}'..='\u{E007F}' // language tags
        )
}

/// Write the escaped form of `c` to `f`.
fn write_escaped_char<W: Write>(f: &mut W, c: char) -> std::fmt::Result {
    let v = c as u32;
    if v <= 0xFF {
        write!(f, "\\x{v:02X}")
    } else {
        write!(f, "\\u{{{v:04X}}}")
    }
}

/// Write the sanitized contents of `raw` to `f`.
pub fn write_sanitized<W: Write>(f: &mut W, raw: &str) -> std::fmt::Result {
    // Would it be faster to do a pass to see if we don't need an escape and write
    // the whole string first? Maybe with a faster check just for non-control ASCII?
    for c in raw.chars() {
        if needs_escape(c) {
            write_escaped_char(f, c)?;
        } else {
            f.write_char(c)?;
        }
    }
    Ok(())
}

/// A wrapper type that sanitizes the output to Display
pub(crate) struct SanitizedStr<'a> {
    raw: &'a str,
    /// If true, the content is safe to output without sanitizing,
    /// either because it is trusted, or because it isn't going to a terminal.
    is_safe: bool,
}

impl<'a> Display for SanitizedStr<'a> {
    fn fmt(&self, f: &mut Formatter<'_>) -> std::fmt::Result {
        if self.is_safe {
            // We don't need to sanitize anything, just forward
            self.raw.fmt(f)
        } else {
            write_sanitized(f, self.raw)
        }
    }
}

/// Sanitize for terminal output only; raw bytes pass through on pipes/files.
pub fn sanitize_for_term(raw: &str, is_terminal: bool) -> SanitizedStr<'_> {
    SanitizedStr {
        raw,
        is_safe: !is_terminal,
    }
}

/// Sanitize path bytes for display. Control and format characters are
/// escaped as in [`write_sanitized`]; bytes that are not valid UTF-8 are
/// escaped as `\xNN` instead of being replaced with U+FFFD, so the output
/// still identifies the file.
#[cfg(unix)]
pub fn sanitize_bytes_for_term(raw: &[u8]) -> Cow<'_, str> {
    if let Ok(raw_str) = std::str::from_utf8(raw) {
        return if raw_str.chars().any(needs_escape) {
            let mut out = String::with_capacity(raw_str.len() + 8);
            // Writing to a String cannot fail.
            let _ = write_sanitized(&mut out, raw_str);
            Cow::Owned(out)
        } else {
            Cow::Borrowed(raw_str)
        };
    }

    let mut out = String::with_capacity(raw.len() + 16);
    let mut rest = raw;
    while let Err(err) = std::str::from_utf8(rest) {
        let valid_len = err.valid_up_to();
        // `valid_up_to` bytes are valid UTF-8.
        let valid = std::str::from_utf8(&rest[..valid_len]).unwrap();
        let _ = write_sanitized(&mut out, valid);
        let invalid_len = err.error_len().unwrap_or(rest.len() - valid_len);
        for byte in &rest[valid_len..valid_len + invalid_len] {
            let _ = write!(out, "\\x{byte:02X}");
        }
        rest = &rest[valid_len + invalid_len..];
    }
    if !rest.is_empty() {
        let _ = write_sanitized(&mut out, std::str::from_utf8(rest).unwrap());
    }
    Cow::Owned(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sanitize_string(s: &str) -> String {
        SanitizedStr {
            raw: s,
            is_safe: false,
        }
        .to_string()
    }

    #[test]
    fn preserves_safe_content() {
        for s in [
            "hello.txt",
            "résumé.pdf",
            "文档.txt",
            "🦀.rs",
            "a\tb",
            "a\u{FFFD}b",
        ] {
            assert_eq!(sanitize_string(s), s);
        }
    }

    #[test]
    fn strips_osc52_clipboard_payload() {
        let attack = "innocent\x1b]52;c;cHduZWQ=\x1b\\.txt";
        let safe = sanitize_string(attack);
        assert!(!safe.contains('\x1b'));
        assert_eq!(safe, "innocent\\x1B]52;c;cHduZWQ=\\x1B\\.txt");
    }

    #[test]
    fn strips_cr_output_forgery() {
        assert_eq!(sanitize_string("A\rFAKE OUTPUT"), "A\\x0DFAKE OUTPUT");
    }

    #[test]
    fn strips_osc8_hyperlink_injection() {
        let attack = "phish\x1b]8;;https:evil.example\x1b\\phony.txt";
        assert!(!sanitize_string(attack).contains('\x1b'));
    }

    #[test]
    fn strips_del() {
        assert_eq!(sanitize_string("a\x7fb"), "a\\x7Fb");
    }

    #[test]
    fn strips_bel_and_null() {
        assert_eq!(sanitize_string("a\x07b"), "a\\x07b");
        assert_eq!(sanitize_string("a\0b"), "a\\x00b");
    }

    #[test]
    fn escape_preserves_information() {
        let s = "name\x1bX\x07Y.txt";
        assert_eq!(sanitize_string(s), "name\\x1BX\\x07Y.txt");
    }

    #[test]
    fn strips_c1_csi_and_osc_initiators() {
        // U+009B is CSI, U+009D is OSC; dangerous on 8-bit-control terminals.
        assert_eq!(sanitize_string("\u{9b}31m"), "\\x9B31m");
        assert_eq!(sanitize_string("\u{9d}0;pwned\u{9c}"), "\\x9D0;pwned\\x9C");
    }

    #[test]
    fn strips_bidi_overrides_and_zero_width() {
        // Trojan-Source style RLO/LRO that flip rendered order of filename text.
        assert_eq!(
            sanitize_string("safe\u{202E}fil\u{202D}gnp.exe"),
            "safe\\u{202E}fil\\u{202D}gnp.exe"
        );
        // Zero-width space and BOM are also format chars used to disguise filenames.
        assert_eq!(sanitize_string("a\u{200B}b"), "a\\u{200B}b");
        assert_eq!(sanitize_string("\u{FEFF}name"), "\\u{FEFF}name");
    }

    #[test]
    fn strips_unicode_line_separators() {
        assert_eq!(sanitize_string("A\u{2028}B"), "A\\u{2028}B");
        assert_eq!(sanitize_string("A\u{2029}B"), "A\\u{2029}B");
    }

    #[test]
    fn keeps_legitimate_unicode_features() {
        // Variation selectors (U+FE0F, U+E0100..) modify preceding glyphs in CJK/emoji
        // and are legitimate in filenames. Private-use chars are used by icon fonts.
        for s in [
            "heart\u{2764}\u{FE0F}.txt",
            "icon\u{E000}.cfg",
            "cjk\u{6F22}\u{E0101}.txt",
        ] {
            assert_eq!(sanitize_string(s), s);
        }
    }

    #[test]
    fn maybe_sanitize_passthrough_when_not_terminal() {
        let attack = "x\x1by";
        // Pipe context: bytes pass through unchanged (zero-copy).
        let out = sanitize_for_term(attack, false).to_string();
        assert_eq!(out, attack);
        // TTY context: escapes apply.
        assert_eq!(sanitize_for_term(attack, true).to_string(), "x\\x1By");
    }

    #[cfg(unix)]
    #[test]
    fn sanitize_bytes_escapes_non_utf8_and_controls() {
        assert_eq!(
            &*sanitize_bytes_for_term(b"test1/test_\xFEinvalid.txt"),
            "test1/test_\\xFEinvalid.txt"
        );
        assert_eq!(&*sanitize_bytes_for_term(b"a\x1b.txt"), "a\\x1B.txt");
        assert_eq!(
            &*sanitize_bytes_for_term("stra\u{202E}ng".as_bytes()),
            "stra\\u{202E}ng"
        );
        // Incomplete multi-byte sequence at the end.
        assert_eq!(&*sanitize_bytes_for_term(b"a\xE2\x82"), "a\\xE2\\x82");
        // Valid UTF-8 with nothing to escape stays borrowed.
        assert!(matches!(
            sanitize_bytes_for_term(b"plain.txt"),
            Cow::Borrowed(_)
        ));
    }
}
