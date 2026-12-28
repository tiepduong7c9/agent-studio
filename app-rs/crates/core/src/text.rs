//! Byte-offset helpers for `&str`. Slicing a string at a byte offset that is
//! not a char boundary panics, and a panic inside a GPUI callback aborts the
//! app — so offsets that come from outside (a text field's caret, a laid-out
//! text's hit test, arithmetic on another string) go through these first.

/// The largest char boundary `<= ix` (clamped to the text's length).
pub fn floor_boundary(s: &str, ix: usize) -> usize {
    let mut ix = ix.min(s.len());
    while !s.is_char_boundary(ix) {
        ix -= 1;
    }
    ix
}

/// Whether `s` starts with ASCII `prefix`, ignoring ASCII case. Compares
/// bytes, so it never slices `s` inside a multi-byte char.
pub fn starts_with_ignore_ascii_case(s: &str, prefix: &str) -> bool {
    s.as_bytes().get(..prefix.len()).is_some_and(|h| h.eq_ignore_ascii_case(prefix.as_bytes()))
}

/// Tricky non-ASCII strings for the no-panic tests of every text function
/// (used by the tests of this crate and of `ui`/`app`).
pub const TRICKY: &[&str] = &[
    "Press ⌘K to open – then ⌘⇧P — done",
    "“quoted” ‘single’ … ellipsis",
    "Tiếng Việt có dấu: Nguyễn, Hà Nội, phở",
    "Tie\u{0302}\u{0301}ng Vie\u{0323}\u{0302}t (decomposed combining marks)",
    "emoji 👩‍💻 ZWJ 👨‍👩‍👧‍👦 flags 🇻🇳🇬🇧 skin 👍🏽 and ❤️",
    "中文测试，日本語のテキスト、한국어 텍스트",
    "⌘https://example.com/⌘ and –www.example.org– and —http://x.y—",
    "www⌘.example.com https⌘://x http:/⌘/x www.⌘ https://⌘ wWw.É.com",
    "see src/Ứng/app.rs:12 and `README.md` and ./tệp.txt:3:4",
    "**bold ⌘** _it–alic_ `code ✓` ~~gone—~~ [link “x”](https://a.b/ç) ![ảnh](ảnh.png)",
    "| a ⌘ | b – |\n|---|---|\n| 👩‍💻 | https://例え.jp/パス |",
    "- [x] xong ✓\n- [ ] chưa ✗\n  1. lồng\n\n> trích dẫn “x”\n\n```rs\nlet s = \"⌘\";\n```",
    "file:/ảnh.png file:///ảnh.png data:image/png;base64,ä ?é#ü",
    "2024-01-02T03:04:05+0é:0 2024-01-02T03:04:05.é+00:00",
    "@kỹ-năng @⌘ @👩‍💻",
    "a\u{0301}\u{0302}\u{0303}\u{0304} zalgo z\u{0335}\u{0321}a\u{0336}l\u{0337}g\u{0338}o",
];

/// Every char-boundary prefix of `s` (including "" and `s`).
pub fn prefixes(s: &str) -> impl Iterator<Item = &str> {
    (0..=s.len()).filter(|&i| s.is_char_boundary(i)).map(move |i| &s[..i])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn floor_boundary_lands_on_chars() {
        let s = "a⌘b";
        assert_eq!((0..=6).map(|i| floor_boundary(s, i)).collect::<Vec<_>>(), [0, 1, 1, 1, 4, 5, 5]);
        for t in TRICKY {
            for i in 0..=t.len() + 2 {
                let b = floor_boundary(t, i);
                assert!(b <= i && t.is_char_boundary(b));
            }
        }
    }

    #[test]
    fn prefix_compare() {
        assert!(starts_with_ignore_ascii_case("HTTPS://x", "https://"));
        assert!(!starts_with_ignore_ascii_case("http⌘", "https://"));
        assert!(!starts_with_ignore_ascii_case("ww", "www."));
        assert!(!starts_with_ignore_ascii_case("ww⌘.", "www."));
        for t in TRICKY {
            for p in prefixes(t) {
                let _ = starts_with_ignore_ascii_case(p, "https://");
            }
        }
    }
}
