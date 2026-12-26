//! Highlighted code (CHAT-009): token colours and a per-view cache of
//! `studio_core::highlight` results, so a frame only hashes the block text.
//! While a block streams in, each new text resumes from the last result (see
//! `highlight::highlight`), so only the new lines are parsed.

use crate::theme;
use gpui::{rgb, FontStyle, FontWeight, HighlightStyle};
use std::cell::RefCell;
use std::collections::{HashMap, VecDeque};
use std::hash::{Hash, Hasher};
use std::ops::Range;
use std::rc::Rc;
use studio_core::highlight::{self, Highlight, Token};

pub fn token_style(t: Token) -> HighlightStyle {
    let (color, bold, italic) = match t {
        Token::Comment => (theme::SYN_COMMENT, false, true),
        Token::String => (theme::GREEN, false, false),
        Token::Number | Token::Constant => (theme::ORANGE, false, false),
        Token::Keyword => (theme::SYN_KEYWORD, false, false),
        Token::Operator => (theme::SYN_OPERATOR, false, false),
        Token::Function => (theme::ACCENT, false, false),
        Token::Type => (theme::YELLOW, false, false),
        Token::Tag => (theme::ACCENT, false, false),
        Token::Attribute => (theme::YELLOW, false, true),
        Token::Variable => (theme::SYN_VARIABLE, false, false),
        Token::Inserted => (theme::GREEN, false, false),
        Token::Deleted => (theme::RED, false, false),
        Token::Heading => (theme::ACCENT, true, false),
    };
    HighlightStyle {
        color: Some(rgb(color).into()),
        font_weight: bold.then_some(FontWeight::BOLD),
        font_style: italic.then_some(FontStyle::Italic),
        ..Default::default()
    }
}

pub fn styles(h: &Highlight) -> Vec<(Range<usize>, HighlightStyle)> {
    h.spans.iter().map(|(r, t)| (r.clone(), token_style(*t))).collect()
}

const CAP: usize = 256;

#[derive(Default)]
struct Inner {
    done: HashMap<u64, Option<Rc<Highlight>>>,
    order: VecDeque<u64>,
    /// The latest result per language (resume point for a growing block).
    last: HashMap<String, Rc<Highlight>>,
    computed: usize,
}

/// Highlight results by (language, text). Cheap to clone (shared).
#[derive(Clone, Default)]
pub struct HighlightCache(Rc<RefCell<Inner>>);

fn key(lang: &str, text: &str) -> u64 {
    let mut h = std::collections::hash_map::DefaultHasher::new();
    lang.hash(&mut h);
    text.hash(&mut h);
    h.finish()
}

impl HighlightCache {
    /// The highlight of `text` as `lang` (`None`: unknown language or too large).
    pub fn get(&self, lang: &str, text: &str) -> Option<Rc<Highlight>> {
        if lang.is_empty() {
            return None;
        }
        let k = key(lang, text);
        let mut inner = self.0.borrow_mut();
        if let Some(h) = inner.done.get(&k) {
            return h.clone();
        }
        let prev = inner.last.get(lang).cloned();
        let h = highlight::highlight(lang, text, prev.as_deref()).map(Rc::new);
        inner.computed += 1;
        if let Some(h) = &h {
            inner.last.insert(lang.to_string(), h.clone());
        }
        inner.done.insert(k, h.clone());
        inner.order.push_back(k);
        while inner.order.len() > CAP {
            if let Some(old) = inner.order.pop_front() {
                inner.done.remove(&old);
            }
        }
        h
    }

    /// How many highlights were computed (not served from the cache).
    pub fn computed(&self) -> usize {
        self.0.borrow().computed
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cache_hits_and_streams() {
        let c = HighlightCache::default();
        assert!(c.get("", "x").is_none());
        let a = c.get("rust", "fn a() {}\n").unwrap();
        let b = c.get("rust", "fn a() {}\n").unwrap();
        assert!(Rc::ptr_eq(&a, &b));
        assert_eq!(c.computed(), 1);
        let grown = c.get("rust", "fn a() {}\nlet x = 1;\n").unwrap();
        assert_eq!(*grown, highlight::highlight("rust", "fn a() {}\nlet x = 1;\n", None).unwrap());
        assert!(c.get("mermaid", "graph TD").is_none());
        assert!(!styles(&grown).is_empty());
    }
}
