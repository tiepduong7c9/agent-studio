//! Syntax highlighting for code blocks (CHAT-009; an improvement — the
//! Electron chat has none). syntect with its bundled Sublime syntaxes and the
//! pure-Rust `fancy-regex` engine; the output is a list of byte ranges with a
//! [`Token`] class, so colours stay with the UI theme.
//!
//! Streaming: [`highlight`] can resume from a previous result whose text is a
//! prefix of the new one (only whole lines are reused), so a code block that
//! grows chunk by chunk is not re-highlighted from the top every time.

use std::collections::HashMap;
use std::ops::Range;
use std::sync::OnceLock;
use syntect::parsing::{ParseState, Scope, ScopeStack, SyntaxReference, SyntaxSet};

/// What a span of code is, for colouring.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Token {
    Comment,
    String,
    Number,
    Constant,
    Keyword,
    Operator,
    Function,
    Type,
    Tag,
    Attribute,
    Variable,
    Inserted,
    Deleted,
    Heading,
}

/// Blocks larger than this are left plain (the UI must stay responsive).
pub const MAX_HIGHLIGHT_BYTES: usize = 256 * 1024;
/// Lines longer than this end highlighting (minified code makes regexes crawl).
pub const MAX_LINE_BYTES: usize = 4000;

fn syntaxes() -> &'static SyntaxSet {
    static SET: OnceLock<SyntaxSet> = OnceLock::new();
    SET.get_or_init(SyntaxSet::load_defaults_newlines)
}

/// Load the syntax definitions and compile the common languages' regexes now
/// (call it off the UI thread at startup): the first block of a language
/// otherwise pays ~50 ms of regex compilation.
pub fn warm_up() {
    let _ = syntaxes();
    for (lang, sample) in [
        ("rust", "/// d\npub fn f(x: &str) -> Option<u8> { let s = \"a\"; x.parse().ok() } // c\n"),
        ("ts", "export async function f(a: string) { const b = `x${a}`; return JSON.parse(b) } // c\n"),
        ("python", "def f(x: int) -> int:\n    \"\"\"d\"\"\"\n    return x + 1  # c\n"),
        ("bash", "for f in *.rs; do echo \"$f\" | grep -n x; done # c\n"),
        ("json", "{\"a\": [1, true, null, \"s\"]}\n"),
        ("diff", "@@ -1 +1 @@\n-a\n+b\n"),
    ] {
        let _ = highlight(lang, sample, None);
    }
}

/// Fence info string → syntax. The bundled set has no TypeScript/TSX/TOML
/// grammar: TS/TSX use JavaScript's (keywords, strings, comments, numbers
/// come out right; type annotations stay plain).
pub fn syntax_for(lang: &str) -> Option<&'static SyntaxReference> {
    let l = lang.trim().to_ascii_lowercase();
    let token = match l.as_str() {
        "" | "text" | "txt" | "plain" | "plaintext" | "output" | "log" => return None,
        "ts" | "tsx" | "typescript" | "mts" | "cts" | "jsx" | "javascript" | "mjs" | "cjs" | "node" => "js",
        "sh" | "shell" | "bash" | "zsh" | "console" | "shellsession" | "terminal" => "bash",
        "jsonc" | "json5" => "json",
        "yml" => "yaml",
        "py" | "python3" => "py",
        "rs" => "rs",
        "c++" | "hpp" | "cc" => "cpp",
        "patch" => "diff",
        "objc" | "objective-c" => "m",
        "golang" => "go",
        "md" | "markdown" => "md",
        "rb" => "rb",
        other => other,
    };
    let ss = syntaxes();
    ss.find_syntax_by_token(token).filter(|s| s.name != "Plain Text")
}

fn classify(scope: Scope) -> Option<Token> {
    let s = scope.build_string();
    let starts = |p: &str| s == p || s.starts_with(&format!("{p}."));
    Some(if starts("comment") {
        Token::Comment
    } else if starts("string") || starts("constant.character.escape") {
        Token::String
    } else if starts("constant.numeric") {
        Token::Number
    } else if starts("constant") || starts("support.constant") || starts("variable.language") {
        Token::Constant
    } else if starts("keyword.operator") {
        Token::Operator
    } else if starts("keyword") || starts("storage") {
        Token::Keyword
    } else if starts("entity.name.function")
        || starts("support.function")
        || starts("variable.function")
        || starts("meta.function-call.identifier")
    {
        Token::Function
    } else if starts("entity.name.type")
        || starts("entity.name.class")
        || starts("entity.name.struct")
        || starts("entity.name.enum")
        || starts("entity.name.trait")
        || starts("entity.other.inherited-class")
        || starts("support.type")
        || starts("support.class")
    {
        Token::Type
    } else if starts("entity.name.tag") {
        Token::Tag
    } else if starts("entity.other.attribute-name") {
        Token::Attribute
    } else if starts("variable.parameter") || starts("variable.other.member") {
        Token::Variable
    } else if starts("markup.inserted") {
        Token::Inserted
    } else if starts("markup.deleted") {
        Token::Deleted
    } else if starts("markup.heading") || starts("entity.name.section") || starts("meta.diff.range") || starts("meta.diff.header") {
        Token::Heading
    } else {
        return None;
    })
}

/// The innermost scope of the stack that has a colour.
fn token_of(stack: &ScopeStack, cache: &mut HashMap<Scope, Option<Token>>) -> Option<Token> {
    stack.as_slice().iter().rev().find_map(|&sc| *cache.entry(sc).or_insert_with(|| classify(sc)))
}

#[derive(Clone)]
struct Resume {
    /// The text up to the end of its last complete line.
    prefix: String,
    state: ParseState,
    stack: ScopeStack,
    spans: usize,
    last: Option<(Range<usize>, Token)>,
}

/// A highlighted text: sorted, non-overlapping byte ranges (unclassified
/// text has no span).
#[derive(Clone)]
pub struct Highlight {
    pub lang: String,
    pub spans: Vec<(Range<usize>, Token)>,
    resume: Option<Resume>,
}

impl std::fmt::Debug for Highlight {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Highlight").field("lang", &self.lang).field("spans", &self.spans).finish()
    }
}

impl PartialEq for Highlight {
    fn eq(&self, o: &Self) -> bool {
        self.lang == o.lang && self.spans == o.spans
    }
}

/// Whether highlighting `text` can resume from `prev` (a streaming block that
/// grew), i.e. only its new lines need parsing.
pub fn resumes(prev: Option<&Highlight>, lang: &str, text: &str) -> bool {
    prev.is_some_and(|p| p.lang == lang && p.resume.as_ref().is_some_and(|r| text.starts_with(&r.prefix)))
}

/// Highlight `text` as `lang`; `None` for an unknown language or a block too
/// large to highlight. `prev` (an earlier result for a text this one extends)
/// lets the work resume at its last complete line.
pub fn highlight(lang: &str, text: &str, prev: Option<&Highlight>) -> Option<Highlight> {
    if text.len() > MAX_HIGHLIGHT_BYTES {
        return None;
    }
    let syntax = syntax_for(lang)?;
    let ss = syntaxes();
    let resumed =
        prev.filter(|p| p.lang == lang).and_then(|p| p.resume.as_ref().map(|r| (p, r))).filter(|(_, r)| text.starts_with(&r.prefix));
    let (mut spans, mut state, mut stack, start) = match resumed {
        Some((p, r)) => {
            let mut s = p.spans[..r.spans.saturating_sub(1)].to_vec();
            s.extend(r.last.clone());
            (s, r.state.clone(), r.stack.clone(), r.prefix.len())
        }
        None => (Vec::new(), ParseState::new(syntax), ScopeStack::new(), 0),
    };
    let mut cache = HashMap::new();
    // The resume point is the end of the last complete line: snapshot the state
    // only there. With no new complete line, the old resume point still holds.
    let resume_at = text.rfind('\n').map(|i| i + 1).filter(|&e| e > start);
    let mut resume = if resume_at.is_none() { resumed.map(|(_, r)| r.clone()) } else { None };
    let mut pos = start;
    let push = |spans: &mut Vec<(Range<usize>, Token)>, r: Range<usize>, t: Option<Token>| {
        let Some(t) = t else { return };
        if r.is_empty() {
            return;
        }
        match spans.last_mut() {
            Some((last, lt)) if *lt == t && last.end == r.start => last.end = r.end,
            _ => spans.push((r, t)),
        }
    };
    while pos < text.len() {
        let end = text[pos..].find('\n').map_or(text.len(), |i| pos + i + 1);
        let line = &text[pos..end];
        if line.len() > MAX_LINE_BYTES {
            resume = None;
            break;
        }
        // A partial last line is highlighted, but never becomes a resume point.
        let complete = line.ends_with('\n');
        let owned;
        let parse_line = if complete {
            line
        } else {
            owned = format!("{line}\n");
            &owned
        };
        let Ok(ops) = state.parse_line(parse_line, ss) else { break };
        let mut last = 0;
        for (off, op) in ops {
            let off = off.min(line.len());
            push(&mut spans, pos + last..pos + off, token_of(&stack, &mut cache));
            last = off;
            if stack.apply(&op).is_err() {
                break;
            }
        }
        push(&mut spans, pos + last..end, token_of(&stack, &mut cache));
        pos = end;
        if complete && Some(pos) == resume_at {
            // The last span may still grow (merge with the next line's): keep its state here.
            resume = Some(Resume {
                prefix: text[..pos].to_string(),
                state: state.clone(),
                stack: stack.clone(),
                spans: spans.len(),
                last: spans.last().cloned(),
            });
        }
    }
    Some(Highlight { lang: lang.to_string(), spans, resume })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tokens(lang: &str, text: &str) -> Vec<(String, Token)> {
        highlight(lang, text, None).unwrap().spans.into_iter().map(|(r, t)| (text[r].to_string(), t)).collect()
    }

    #[test]
    fn rust_tokens() {
        let t = tokens("rust", "// hi\nfn main() {\n    let x = \"s\"; 42\n}\n");
        assert!(t.contains(&("// hi\n".into(), Token::Comment)), "{t:?}");
        assert!(t.contains(&("fn".into(), Token::Keyword)), "{t:?}");
        assert!(t.contains(&("main".into(), Token::Function)), "{t:?}");
        assert!(t.iter().any(|(s, k)| s.contains("\"s\"") && *k == Token::String), "{t:?}");
        assert!(t.contains(&("42".into(), Token::Number)), "{t:?}");
    }

    #[test]
    fn languages_and_aliases() {
        for l in [
            "ts", "tsx", "js", "py", "bash", "sh", "json", "yaml", "yml", "go", "c", "cpp", "java", "html", "css", "sql", "diff", "rb",
            "md",
        ] {
            assert!(syntax_for(l).is_some(), "{l}");
        }
        for l in ["", "text", "toml-ish-unknown", "mermaid"] {
            assert!(syntax_for(l).is_none(), "{l}");
        }
        assert!(highlight("nope", "x", None).is_none());
        let t = tokens("ts", "const a: number = 1 // c");
        assert!(t.contains(&("const".into(), Token::Keyword)) || t.contains(&("const".into(), Token::Constant)), "{t:?}");
        let d = tokens("diff", "@@ -1 +1 @@\n-a\n+b\n");
        assert!(d.iter().any(|(s, k)| s.starts_with("+b") && *k == Token::Inserted), "{d:?}");
        assert!(d.iter().any(|(s, k)| s.starts_with("-a") && *k == Token::Deleted), "{d:?}");
    }

    #[test]
    fn spans_are_sorted_and_in_bounds() {
        let text = "def f(x):\n    \"\"\"doc\"\"\"\n    return x + 1  # é ü\n";
        let h = highlight("python", text, None).unwrap();
        let mut end = 0;
        for (r, _) in &h.spans {
            assert!(r.start >= end && r.end <= text.len() && text.is_char_boundary(r.start) && text.is_char_boundary(r.end));
            end = r.end;
        }
    }

    #[test]
    fn streaming_resume_equals_full() {
        let text = "fn a() {\n    let s = \"multi\nline string\";\n    /* block\n comment */ b(1, 2.5);\n}\n// end";
        let mut prev: Option<Highlight> = None;
        for end in (1..=text.len()).filter(|&e| text.is_char_boundary(e)) {
            let part = &text[..end];
            let inc = highlight("rust", part, prev.as_ref()).unwrap();
            let full = highlight("rust", part, None).unwrap();
            assert_eq!(inc, full, "prefix {part:?}");
            prev = Some(inc);
        }
    }

    /// `cargo test --release -p studio_core -- --ignored --nocapture bench_highlight`
    #[test]
    #[ignore]
    fn bench_highlight() {
        let unit = "/// Doc comment.\npub fn parse_line(line: &str) -> Option<(&str, &str)> {\n    let (k, v) = line.split_once('=')?; // split\n    Some((k.trim(), v.trim()))\n}\n\n";
        let text = unit.repeat(80); // 480 lines, ~13 KB
        let t0 = std::time::Instant::now();
        warm_up();
        eprintln!("load syntaxes: {:?}", t0.elapsed());
        let t0 = std::time::Instant::now();
        let full = highlight("rust", &text, None).unwrap();
        eprintln!("full {} lines ({} B), first use: {:?}, {} spans", text.lines().count(), text.len(), t0.elapsed(), full.spans.len());
        let t0 = std::time::Instant::now();
        let _ = highlight("rust", &text, None).unwrap();
        eprintln!("full again (regexes compiled): {:?}", t0.elapsed());
        // Streaming: 40-byte chunks, each resumed from the previous result.
        let mut prev: Option<Highlight> = None;
        let mut times = Vec::new();
        let mut end = 0;
        while end < text.len() {
            end = (end + 40).min(text.len());
            let t = std::time::Instant::now();
            prev = highlight("rust", &text[..end], prev.as_ref());
            times.push(t.elapsed());
        }
        times.sort();
        eprintln!(
            "streaming {} chunks: p50 {:?}, p95 {:?}, max {:?}",
            times.len(),
            times[times.len() / 2],
            times[times.len() * 95 / 100],
            times[times.len() - 1]
        );
    }

    #[test]
    fn limits() {
        let big = "x".repeat(MAX_HIGHLIGHT_BYTES + 1);
        assert!(highlight("rust", &big, None).is_none());
        let long = format!("let a = 1;\n{}\nlet b = 2;\n", "y".repeat(MAX_LINE_BYTES + 1));
        let h = highlight("rust", &long, None).unwrap();
        assert!(h.spans.iter().all(|(r, _)| r.end <= 11));
    }
}
