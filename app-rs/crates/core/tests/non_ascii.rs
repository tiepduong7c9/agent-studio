//! Non-ASCII text through every text function of studio_core: real-world
//! cases for the functions that used to slice inside a char, and a
//! property-style pass (every char-boundary prefix and suffix of tricky
//! strings, every byte offset for offset-taking functions) that only asserts
//! "no panic" and "offsets stay on char boundaries".

use serde_json::json;
use std::collections::HashSet;
use studio_core::cards::{display_title, tool_output, ToolCard};
use studio_core::composer::{
    apply_mention, caret_on_first_line, caret_on_last_line, cmd_query, mention_query, parse_resume, quote_selection,
};
use studio_core::file_refs::{is_file_shaped, path_tokens, FileMatcher};
use studio_core::fuzzy::fuzzy_match;
use studio_core::markdown::{self, Fragment};
use studio_core::media::{classify_image_src, decode_data_url, decode_uri_component, is_fence_closed, text_key, ImageSrc, ImageSrcOptions};
use studio_core::selection::{SelPos, Selection};
use studio_core::session::parse_iso_ms;
use studio_core::text::{prefixes, TRICKY};

fn suffixes(s: &str) -> impl Iterator<Item = &str> {
    (0..=s.len()).filter(|&i| s.is_char_boundary(i)).map(move |i| &s[i..])
}

/// Every prefix and every suffix of every tricky string.
fn pieces() -> Vec<String> {
    TRICKY.iter().flat_map(|s| prefixes(s).chain(suffixes(s)).map(str::to_string)).collect()
}

#[test]
fn iso_offset_with_non_ascii_does_not_panic() {
    // `rest[3..4]` used to cut inside "é" (bytes 2..4 of "+0é00").
    assert_eq!(parse_iso_ms("2024-01-02T03:04:05+0é00"), None);
    assert_eq!(parse_iso_ms("2024-01-02T03:04:05+é:00"), None);
    assert_eq!(parse_iso_ms("2024-01-02T03:04:05.é+00:00"), None);
    assert_eq!(parse_iso_ms("2024-01-02T03:04:05⌘"), None);
    assert_eq!(parse_iso_ms("2026-12-27T01:00:00+01:00"), Some(1_798_329_600_000.0));
    for p in pieces() {
        let _ = parse_iso_ms(&p);
        let _ = parse_iso_ms(&format!("2024-01-02T03:04:05{p}"));
    }
}

#[test]
fn file_urls_with_non_ascii_do_not_panic() {
    let opts = ImageSrcOptions { root: Some("/p"), cwd: Some("/p"), extra_roots: &[] };
    // `s[..7]` used to cut inside "ả" (bytes 6..9 of "file:/ảnh.png").
    assert!(matches!(classify_image_src(Some("file:/ảnh.png"), &opts), ImageSrc::Blocked { .. }));
    assert!(matches!(classify_image_src(Some("file:ä"), &opts), ImageSrc::Blocked { .. }));
    match classify_image_src(Some("file:///p/ảnh.png"), &opts) {
        ImageSrc::Blocked { reason } => panic!("blocked: {reason}"),
        other => assert!(format!("{other:?}").contains("ảnh.png"), "{other:?}"),
    }
    for p in pieces() {
        for pre in ["", "file:", "file:/", "file://", "file:///p/", "file://localhost", "data:", "data:image/", "https://", "./"] {
            let s = format!("{pre}{p}");
            let _ = classify_image_src(Some(&s), &opts);
            let _ = decode_data_url(&s);
            let _ = decode_uri_component(&s);
        }
        let _ = is_fence_closed(&format!("```{p}\nx\n```"));
        let _ = is_fence_closed(&p);
        let _ = text_key(&p);
    }
}

#[test]
fn carets_from_the_text_field_are_snapped() {
    let t = "a⌘\nb";
    // Byte 2 is inside "⌘": snapped down to 1, which is before the newline.
    assert!(caret_on_first_line(t, 2, 2));
    assert!(!caret_on_last_line(t, 2, 2));
    assert!(caret_on_last_line(t, 99, 99));
    for s in TRICKY {
        for i in 0..=s.len() + 1 {
            let _ = caret_on_first_line(s, i, i);
            let _ = caret_on_last_line(s, i, i);
        }
    }
}

#[test]
fn composer_text_functions() {
    assert_eq!(mention_query("hỏi @kỹ-năng"), Some("kỹ-năng".into()));
    assert_eq!(apply_mention("hỏi @kỹ", "kỹ-năng"), "hỏi @kỹ-năng ");
    assert_eq!(mention_query("👩‍💻@x"), None);
    for p in pieces() {
        let _ = mention_query(&p);
        let _ = apply_mention(&p, "kỹ");
        let _ = cmd_query(&p);
        let _ = parse_resume(&p);
        let _ = quote_selection(&p, &p);
    }
}

#[test]
fn file_refs_and_cards() {
    let toks: Vec<String> = path_tokens("xem src/Ứng/app.rs:12 – và ./tệp.txt").into_iter().map(|t| t.text).collect();
    // Path chars are ASCII (as in file-refs.ts): a non-ASCII char ends a token.
    assert_eq!(toks, ["src/", "ng/app.rs", "./t", "p.txt"]);
    let files: HashSet<String> = ["src/Ứng/app.rs", "tệp.txt"].iter().map(|s| s.to_string()).collect();
    let m = FileMatcher::new(&files, "/p", Some("/p"));
    // An all-digit token used to underflow in strip_line_ref (debug builds).
    assert_eq!(m.resolve("12"), None);
    assert_eq!(m.resolve("tệp.txt:12:3").map(|f| f.rel), Some("tệp.txt".into()));
    for p in pieces() {
        for t in path_tokens(&p) {
            assert!(p.is_char_boundary(t.index) && p.is_char_boundary(t.index + t.text.len()), "{p:?} {t:?}");
            let _ = m.resolve(&t.text);
        }
        let _ = m.resolve(&p);
        let _ = is_file_shaped(&p);
        let _ = display_title(Some("read"), &p);
        let _ = display_title(None, &format!("Read /a/{p}/b ‘{p}’"));
        let _ = tool_output(&p);
        let _ = tool_output(&format!("```{p}\n{p}\n```"));
        let _ = tool_output(&format!("{p}<system-reminder>{p}</system-reminder>{p}"));
        let _ = fuzzy_match(&p, "src/Ứng/app.rs");
        let _ = fuzzy_match("ứng", &p);
        let c =
            ToolCard::new(Some("edit"), &p, "completed", &[json!({"type": "diff", "path": p, "oldText": p, "newText": format!("{p}\n–")})]);
        assert!(!c.full_title.is_empty() || p.is_empty());
    }
}

/// Selection at every byte offset (also inside chars) copies without panic.
#[test]
fn selection_at_every_offset() {
    for s in TRICKY {
        let frags = [Fragment::plain(s), Fragment::plain("–⌘")];
        for a in 0..=s.len() + 1 {
            for b in [0, 1, 2, a.saturating_add(1), s.len()] {
                let sel = Selection { anchor: SelPos::new(0, 0, a), head: SelPos::new(0, 1, b) };
                let _ = sel.text(|_| frags.to_vec());
                if let Some(r) = sel.frag_range(0, 0, s) {
                    assert!(s.is_char_boundary(r.start) && s.is_char_boundary(r.end));
                }
            }
        }
    }
}

#[cfg(feature = "highlight")]
#[test]
fn highlight_non_ascii() {
    use studio_core::highlight::highlight;
    for s in TRICKY {
        let code = format!("let s = \"{s}\"; // {s}\n/* {s} */ fn f() {{}}\n");
        let mut prev = None;
        for p in prefixes(&code) {
            let h = highlight("rust", p, prev.as_ref());
            if let Some(h) = &h {
                for (r, _) in &h.spans {
                    assert!(p.is_char_boundary(r.start) && p.is_char_boundary(r.end));
                }
            }
            prev = h;
        }
    }
}

#[test]
fn markdown_parse_of_every_piece() {
    for p in pieces() {
        let b = markdown::parse(&p);
        let _ = markdown::plain_text(&b);
    }
}
