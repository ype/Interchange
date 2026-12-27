"""Remove likely passwords and keys from text.

This catches known formats and obvious "password = ..." lines. It can't catch
everything, such as a password mentioned in an ordinary sentence.
"""
import re

GONE = "[removed]"
WHOLE = re.compile("|".join([
    r"-----BEGIN [A-Z ]*PRIVATE KEY-----.*?(?:-----END [A-Z ]*PRIVATE KEY-----|\Z)",
    r"\bsk-[A-Za-z0-9_-]{16,}",                         # Anthropic, OpenAI
    r"\b[sr]k_(?:live|test)_[A-Za-z0-9]{16,}",          # Stripe
    r"\bgh[pousr]_[A-Za-z0-9]{20,}", r"\bgithub_pat_[A-Za-z0-9_]{20,}", r"\bglpat-[A-Za-z0-9_-]{16,}",
    r"\b(?:AKIA|ASIA)[A-Z0-9]{16}\b", r"\bAIza[A-Za-z0-9_-]{30,}", r"\bya29\.[A-Za-z0-9_-]{20,}",
    r"\bxox[a-z]-[A-Za-z0-9-]{10,}", r"\bnpm_[A-Za-z0-9]{30,}", r"\bpypi-[A-Za-z0-9_-]{30,}",
    r"\beyJ[A-Za-z0-9_-]{8,}\.[A-Za-z0-9_-]{8,}\.[A-Za-z0-9_-]*",  # JWT
]), re.S)
AFTER = [
    re.compile(r"(?i)(\b(?:bearer|basic)\s+)([A-Za-z0-9._~+/=-]{16,})"),
    re.compile(r"(\b[a-z][a-z0-9+.-]*://[^\s:/@]*:)([^\s/@]+)(?=@)", re.I),  # user:password@host
    re.compile(r"""(?ix)(\b[\w.-]*(?:password|passwd|passphrase|secret|token|api[_-]?key|access[_-]?key|private[_-]?key)
                   [\w.-]*["']?\s*(?:=|:)\s*)("[^"\n]{4,}"|'[^'\n]{4,}'|[^\s"',;]{6,})"""),
]


def redact(text):
    """Return (clean text, how many things were removed)."""
    text, total = WHOLE.subn(GONE, text)
    for pattern in AFTER:
        def swap(m):
            nonlocal total
            if GONE in m[2]:
                return m[0]
            total += 1
            return m[1] + GONE
        text = pattern.sub(swap, text)
    return text, total
