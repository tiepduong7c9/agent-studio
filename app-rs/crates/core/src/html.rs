//! `html` code fences (MEDIA-007 fallback until Phase 5). Port of
//! `chat-media.ts` `htmlDocument`; checked against the `htmlDocument` cases
//! of `docs/rewrite/fixtures/chat-media.json` (the rest of that file is M4).

/// The document an html block opens as: a full document (doctype or
/// `<html>`) as written; a fragment gets a minimal UTF-8 shell.
pub fn html_document(code: &str) -> String {
    let t = code.trim_start().to_ascii_lowercase();
    let full = t.strip_prefix("<!doctype").is_some_and(|r| r.starts_with(char::is_whitespace))
        || t.strip_prefix("<html").is_some_and(|r| r.starts_with(|c: char| c.is_whitespace() || c == '>'));
    if full {
        return code.to_string();
    }
    format!(
        "<!doctype html><html><head><meta charset=\"utf-8\"><meta name=\"viewport\" content=\"width=device-width, initial-scale=1\"><style>body{{margin:12px;font-family:system-ui,-apple-system,sans-serif}}</style></head><body>{code}</body></html>"
    )
}

/// The fence languages that get the html treatment.
pub fn is_html_lang(lang: &str) -> bool {
    matches!(lang.to_ascii_lowercase().as_str(), "html" | "htm")
}
