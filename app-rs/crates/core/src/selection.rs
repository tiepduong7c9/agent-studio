//! Text selection in model coordinates (CHAT-021): a position is
//! (row, fragment, byte offset), so a selection survives rows being
//! scrolled out of a virtual list and back.

use crate::markdown::Fragment;
use std::ops::Range;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct SelPos {
    pub row: usize,
    pub frag: usize,
    pub offset: usize,
}

impl SelPos {
    pub fn new(row: usize, frag: usize, offset: usize) -> Self {
        SelPos { row, frag, offset }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Selection {
    pub anchor: SelPos,
    pub head: SelPos,
}

impl Selection {
    pub fn caret(p: SelPos) -> Self {
        Selection { anchor: p, head: p }
    }

    pub fn start(&self) -> SelPos {
        self.anchor.min(self.head)
    }

    pub fn end(&self) -> SelPos {
        self.anchor.max(self.head)
    }

    pub fn is_empty(&self) -> bool {
        self.anchor == self.head
    }

    /// The selected byte range of fragment (`row`, `frag`) whose text is
    /// `text`, clamped to char boundaries; `None` if nothing of it is selected.
    pub fn frag_range(&self, row: usize, frag: usize, text: &str) -> Option<Range<usize>> {
        if self.is_empty() {
            return None;
        }
        let (s, e) = (self.start(), self.end());
        let here = (row, frag);
        if here < (s.row, s.frag) || here > (e.row, e.frag) {
            return None;
        }
        let a = if here == (s.row, s.frag) { clamp(text, s.offset) } else { 0 };
        let b = if here == (e.row, e.frag) { clamp(text, e.offset) } else { text.len() };
        (a < b).then_some(a..b)
    }

    /// The selected text. `fragments(row)` returns a row's fragments;
    /// fragments join with their `sep`, rows with a blank line.
    pub fn text<'a>(&self, mut fragments: impl FnMut(usize) -> Vec<Fragment<'a>>) -> String {
        let mut out = String::new();
        if self.is_empty() {
            return out;
        }
        let (s, e) = (self.start(), self.end());
        for row in s.row..=e.row {
            let mut row_text = String::new();
            let mut any = false;
            for (fi, f) in fragments(row).into_iter().enumerate() {
                let Some(r) = self.frag_range(row, fi, f.text) else { continue };
                if any {
                    row_text.push_str(f.sep);
                }
                any = true;
                row_text.push_str(&f.text[r]);
            }
            if any {
                if !out.is_empty() {
                    out.push_str("\n\n");
                }
                out.push_str(&row_text);
            }
        }
        out
    }
}

fn clamp(text: &str, mut ix: usize) -> usize {
    ix = ix.min(text.len());
    while !text.is_char_boundary(ix) {
        ix -= 1;
    }
    ix
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rows(row: usize) -> Vec<Fragment<'static>> {
        match row {
            0 => vec![Fragment { text: "Hello world", sep: "\n", inline: None, file: None }],
            1 => vec![
                Fragment { text: "First para", sep: "\n", inline: None, file: None },
                Fragment { text: "a", sep: "\n", inline: None, file: None },
                Fragment { text: "b", sep: "\t", inline: None, file: None },
            ],
            2 => vec![],
            3 => vec![Fragment { text: "héllo", sep: "\n", inline: None, file: None }],
            _ => vec![],
        }
    }

    #[test]
    fn across_rows_and_fragments() {
        let s = Selection { anchor: SelPos::new(1, 2, 1), head: SelPos::new(0, 0, 6) };
        assert_eq!(s.text(rows), "world\n\nFirst para\na\tb");
        let s = Selection { anchor: SelPos::new(1, 0, 6), head: SelPos::new(3, 0, 2) };
        assert_eq!(s.text(rows), "para\na\tb\n\nh");
        assert_eq!(s.frag_range(3, 0, "héllo"), Some(0..1));
        assert_eq!(s.frag_range(0, 0, "Hello world"), None);
        assert!(Selection::caret(SelPos::new(0, 0, 1)).text(rows).is_empty());
    }
}
