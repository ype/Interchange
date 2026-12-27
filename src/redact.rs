//! Remove likely passwords and keys from text.
//!
//! This catches known formats and obvious "password = ..." lines. It can't
//! catch everything, such as a password mentioned in an ordinary sentence.

use regex::{Captures, Regex};
use std::sync::LazyLock;

const GONE: &str = "[removed]";

static WHOLE: LazyLock<Regex> = LazyLock::new(|| {
    let formats = [
        r"-----BEGIN [A-Z ]*PRIVATE KEY-----.*?(?:-----END [A-Z ]*PRIVATE KEY-----|\z)",
        r"\bsk-[A-Za-z0-9_-]{16,}",                // Anthropic, OpenAI
        r"\b[sr]k_(?:live|test)_[A-Za-z0-9]{16,}", // Stripe
        r"\bgh[pousr]_[A-Za-z0-9]{20,}",
        r"\bgithub_pat_[A-Za-z0-9_]{20,}",
        r"\bglpat-[A-Za-z0-9_-]{16,}",
        r"\b(?:AKIA|ASIA)[A-Z0-9]{16}\b",
        r"\bAIza[A-Za-z0-9_-]{30,}",
        r"\bya29\.[A-Za-z0-9_-]{20,}",
        r"\bxox[a-z]-[A-Za-z0-9-]{10,}",
        r"\bnpm_[A-Za-z0-9]{30,}",
        r"\bpypi-[A-Za-z0-9_-]{30,}",
        r"\beyJ[A-Za-z0-9_-]{8,}\.[A-Za-z0-9_-]{8,}\.[A-Za-z0-9_-]*", // JWT
    ];
    Regex::new(&format!("(?s){}", formats.join("|"))).unwrap()
});

/// Each pattern keeps what comes before (1) and after (3) the secret (2).
static AFTER: LazyLock<[Regex; 3]> = LazyLock::new(|| {
    [
        r"(?i)(\b(?:bearer|basic)\s+)([A-Za-z0-9._~+/=-]{16,})()",
        r"(?i)(\b[a-z][a-z0-9+.-]*://[^\s:/@]*:)([^\s/@]+)(@)", // user:password@host
        r#"(?ix)(\b[\w.-]*(?:password|passwd|passphrase|secret|token|api[_-]?key|access[_-]?key|private[_-]?key)
           [\w.-]*["']?\s*(?:=|:)\s*)("[^"\n]{4,}"|'[^'\n]{4,}'|[^\s"',;]{6,})()"#,
    ]
    .map(|p| Regex::new(p).unwrap())
});

/// Return the clean text and how many things were removed.
pub fn redact(text: &str) -> (String, usize) {
    let mut total = WHOLE.find_iter(text).count();
    let mut text = WHOLE.replace_all(text, GONE).into_owned();
    for pattern in AFTER.iter() {
        text = pattern
            .replace_all(&text, |m: &Captures| {
                if m[2].contains(GONE) {
                    return m[0].to_string();
                }
                total += 1;
                format!("{}{GONE}{}", &m[1], &m[3])
            })
            .into_owned();
    }
    (text, total)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn known_keys() {
        // Fake keys, joined here so secret scanners don't flag this file.
        let a = "a1B2".repeat(9);
        let keys = [
            format!("sk-{}-{a}", "ant"),
            format!("gh{}_{a}", "p"),
            format!("AK{}{}", "IA", "ABCD1234".repeat(2)),
            format!("eyJ{}.{}.abcDEF123", "hbGciOiJI", "eyJzdWIiOiIx"),
            format!("sk_{}_{a}", "live"),
            format!("-----BEGIN RSA {0}-----\nMIIabc\n-----END RSA {0}-----", "PRIVATE KEY"),
        ];
        for key in keys {
            let clean = redact(&format!("use {key} please"));
            assert_eq!(clean, ("use [removed] please".to_string(), 1), "{key}");
        }
    }

    #[test]
    fn assignments() {
        for (text, secret) in [
            ("DB_PASSWORD=hunter22", "hunter22"),
            ("\"api_key\": \"abc def 1\"", "abc def"),
            ("Authorization: Bearer abcdef0123456789xyz", "abcdef0123"),
            ("postgres://bob:s3cret@db/x", "s3cret"),
            ("password: 'my pass, word'", "word'"),
        ] {
            assert!(!redact(text).0.contains(secret), "{text}");
        }
        assert_eq!(redact("postgres://bob:s3cret@db/x").0, "postgres://bob:[removed]@db/x");
    }

    #[test]
    fn ordinary_text_is_kept() {
        for text in [
            "Judge cost per token, not per call",
            "https://example.com/a:b",
            "The password policy is weak",
            "Basic ideas about secret gardens",
        ] {
            assert_eq!(redact(text), (text.to_string(), 0));
        }
    }
}
