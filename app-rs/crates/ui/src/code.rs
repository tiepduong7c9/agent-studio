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
use std::sync::{Arc, Mutex};
use studio_core::highlight::{self, Highlight, Token};

/// A token's colour in the current theme (its tokenColors through
/// `toMonacoRules`, as Electron's Monaco gets them; THEME-003).
pub fn token_style(t: Token) -> HighlightStyle {
    let s = theme::SYN();
    let (color, bold, italic) = match t {
        Token::Comment => (s.comment, false, s.comment_italic),
        Token::String => (s.string, false, false),
        Token::Number => (s.number, false, false),
        Token::Constant => (s.constant, false, false),
        Token::Keyword => (s.keyword, false, false),
        Token::Operator => (s.operator, false, false),
        Token::Function => (s.function, false, false),
        Token::Type => (s.ty, false, false),
        Token::Tag => (s.tag, false, false),
        Token::Attribute => (s.attribute, false, false),
        Token::Variable => (s.variable, false, false),
        Token::Inserted => (theme::GREEN(), false, false),
        Token::Deleted => (theme::RED(), false, false),
        Token::Heading => (s.keyword, true, false),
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

/// Blocks longer than this that can't resume from a streaming result are
/// highlighted on a worker thread (a 500-line block costs ~27 ms); they show
/// plain until the result lands and the waker asks for a redraw.
pub const ASYNC_LINES: usize = 200;

type Pending = Arc<Mutex<Option<Option<Highlight>>>>;

#[derive(Default)]
struct Inner {
    done: HashMap<u64, Option<Rc<Highlight>>>,
    order: VecDeque<u64>,
    /// The latest result per language (resume point for a growing block).
    last: HashMap<String, Rc<Highlight>>,
    computed: usize,
    /// Time spent highlighting on the UI thread (load timing).
    busy: std::time::Duration,
    /// Big blocks being highlighted off the UI thread.
    pending: HashMap<u64, Pending>,
    /// Called (on the worker thread) when a pending result is ready.
    waker: Option<Arc<dyn Fn() + Send + Sync>>,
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
        let h = if let Some(slot) = inner.pending.get(&k).cloned() {
            // Off-thread work: done yet?
            let res = slot.lock().ok().and_then(|mut s| s.take())?;
            inner.pending.remove(&k);
            res.map(Rc::new)
        } else if let Some(waker) = inner.waker.clone().filter(|_| {
            text.lines().count() > ASYNC_LINES && !highlight::resumes(prev.as_deref(), lang, text) && highlight::syntax_for(lang).is_some()
        }) {
            let slot: Pending = Arc::default();
            inner.pending.insert(k, slot.clone());
            let (lang, text) = (lang.to_string(), text.to_string());
            std::thread::spawn(move || {
                let h = highlight::highlight(&lang, &text, None);
                if let Ok(mut s) = slot.lock() {
                    *s = Some(h);
                }
                waker();
            });
            return None;
        } else {
            let t = std::time::Instant::now();
            let h = highlight::highlight(lang, text, prev.as_deref()).map(Rc::new);
            inner.busy += t.elapsed();
            h
        };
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

    /// (highlights computed, time spent on the UI thread, blocks still on a worker).
    pub fn stats(&self) -> (usize, std::time::Duration, usize) {
        let i = self.0.borrow();
        (i.computed, i.busy, i.pending.len())
    }

    /// Highlight big blocks off the UI thread; `waker` runs (on the worker)
    /// when one is ready, so the owner can redraw. Without it, everything is
    /// highlighted in `get`.
    pub fn set_waker(&self, waker: impl Fn() + Send + Sync + 'static) {
        self.0.borrow_mut().waker = Some(Arc::new(waker));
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

    #[test]
    fn big_blocks_highlight_off_thread() {
        let c = HighlightCache::default();
        let (tx, rx) = std::sync::mpsc::channel();
        c.set_waker(move || {
            let _ = tx.send(());
        });
        let big: String = (0..300).map(|i| format!("let x{i} = {i};\n")).collect();
        assert!(c.get("rust", &big).is_none(), "plain until the worker is done");
        rx.recv_timeout(std::time::Duration::from_secs(10)).unwrap();
        let h = c.get("rust", &big).unwrap();
        assert_eq!(*h, highlight::highlight("rust", &big, None).unwrap());
        assert_eq!(c.computed(), 1);
        // A streaming block that grows past the limit resumes in place.
        let grown = format!("{big}let y = 2;\n");
        assert!(c.get("rust", &grown).is_some());
        // Small blocks stay synchronous.
        assert!(c.get("rust", "fn a() {}\n").is_some());
    }
}
