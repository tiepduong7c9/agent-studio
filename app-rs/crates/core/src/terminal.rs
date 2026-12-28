//! The sign-in dialog's terminal (ACCT-003, PLAN D11): a deliberately small
//! screen model for what `claude auth login` prints — plain text, no colours.
//! It understands what a login prompt needs (UTF-8 split across reads, CR /
//! LF / backspace / tab, cursor movement and erase sequences as an Ink-style
//! redraw uses them, OSC 8 hyperlinks) and drops every other escape sequence.
//! There is no full terminal (TERM-* dropped, PLAN D18); since D19 this
//! screen is only read for the sign-in URL and status and shown under "Details".
//! Also: keystrokes → the bytes a terminal sends.

use serde::Serialize;

/// Lines kept above the visible rows.
pub const SCROLLBACK: usize = 500;

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Row {
    pub cells: Vec<char>,
    /// The next row continues this one (auto-wrap), for links that wrap.
    pub wrapped: bool,
}

impl Row {
    pub fn text(&self) -> String {
        self.cells.iter().collect::<String>().trim_end().to_string()
    }
}

#[derive(Clone, Debug, PartialEq)]
enum Mode {
    Ground,
    Esc,
    /// CSI: parameter / intermediate bytes so far.
    Csi(String),
    /// OSC body; `esc` = an ESC was seen (ST is ESC \).
    Osc(String, bool),
    /// DCS / SOS / PM / APC: skipped until ST.
    Skip(bool),
    /// ESC ( / ESC ) …: one charset byte follows.
    Charset,
}

#[derive(Clone, Debug)]
pub struct Screen {
    pub cols: usize,
    pub rows: usize,
    lines: Vec<Row>,
    /// Cursor: line index into `lines`, column.
    row: usize,
    col: usize,
    saved: (usize, usize),
    mode: Mode,
    /// Bytes of a UTF-8 sequence split across reads.
    pending: Vec<u8>,
    /// OSC 8 targets seen, in order, without duplicates.
    pub osc_links: Vec<String>,
    /// The program asked for bracketed paste (`ESC[?2004h`).
    pub bracketed_paste: bool,
    /// Set by any change; the view clears it after a redraw.
    pub dirty: bool,
}

impl Screen {
    pub fn new(cols: usize, rows: usize) -> Screen {
        Screen {
            cols: cols.max(10),
            rows: rows.max(2),
            lines: vec![Row::default()],
            row: 0,
            col: 0,
            saved: (0, 0),
            mode: Mode::Ground,
            pending: Vec::new(),
            osc_links: Vec::new(),
            bracketed_paste: false,
            dirty: false,
        }
    }

    /// The first line on screen (rows above it are scrollback).
    fn top(&self) -> usize {
        self.lines.len().saturating_sub(self.rows)
    }

    pub fn lines(&self) -> &[Row] {
        &self.lines
    }

    pub fn cursor(&self) -> (usize, usize) {
        (self.row, self.col)
    }

    /// The text, one line per row, trailing blanks dropped.
    pub fn text(&self) -> String {
        let mut out: Vec<String> = self.lines.iter().map(Row::text).collect();
        while out.last().is_some_and(|l| l.is_empty()) {
            out.pop();
        }
        out.join("\n")
    }

    /// Feed program output.
    pub fn feed(&mut self, bytes: &[u8]) {
        if bytes.is_empty() {
            return;
        }
        self.dirty = true;
        let mut buf = std::mem::take(&mut self.pending);
        buf.extend_from_slice(bytes);
        let mut i = 0;
        while i < buf.len() {
            let b = buf[i];
            // Escape sequences are ASCII; text is decoded as UTF-8.
            if b < 0x80 || !matches!(self.mode, Mode::Ground) {
                self.byte(b);
                i += 1;
                continue;
            }
            let len = match b {
                0xc0..=0xdf => 2,
                0xe0..=0xef => 3,
                0xf0..=0xf7 => 4,
                _ => {
                    self.put('\u{fffd}');
                    i += 1;
                    continue;
                }
            };
            if i + len > buf.len() {
                self.pending = buf[i..].to_vec();
                return;
            }
            match std::str::from_utf8(&buf[i..i + len]) {
                Ok(s) => {
                    for c in s.chars() {
                        self.put(c);
                    }
                    i += len;
                }
                Err(_) => {
                    self.put('\u{fffd}');
                    i += 1;
                }
            }
        }
    }

    fn byte(&mut self, b: u8) {
        match std::mem::replace(&mut self.mode, Mode::Ground) {
            Mode::Ground => match b {
                0x1b => self.mode = Mode::Esc,
                b'\r' => self.col = 0,
                b'\n' | 0x0b | 0x0c => self.line_feed(),
                0x08 => self.col = self.col.saturating_sub(1),
                b'\t' => self.col = ((self.col / 8 + 1) * 8).min(self.cols - 1),
                0x00..=0x1f | 0x7f => {}
                _ => self.put(b as char),
            },
            Mode::Esc => match b {
                b'[' => self.mode = Mode::Csi(String::new()),
                b']' => self.mode = Mode::Osc(String::new(), false),
                b'P' | b'X' | b'^' | b'_' => self.mode = Mode::Skip(false),
                b'(' | b')' | b'*' | b'+' => self.mode = Mode::Charset,
                b'7' => self.saved = (self.row.saturating_sub(self.top()), self.col),
                b'8' => self.restore(),
                b'D' => self.line_feed(),
                b'E' => {
                    self.line_feed();
                    self.col = 0;
                }
                b'M' => self.row = self.row.saturating_sub(1).max(self.top()),
                b'c' => self.clear_all(),
                _ => {}
            },
            Mode::Csi(mut p) => {
                if (0x40..=0x7e).contains(&b) {
                    self.csi(&p, b as char);
                } else if p.len() < 64 {
                    p.push(b as char);
                    self.mode = Mode::Csi(p);
                } else {
                    self.mode = Mode::Csi(p);
                }
            }
            Mode::Osc(mut s, esc) => {
                if b == 0x07 || (esc && b == b'\\') {
                    self.osc(&s);
                } else if b == 0x1b {
                    self.mode = Mode::Osc(s, true);
                } else {
                    if s.len() < 8192 {
                        s.push(b as char);
                    }
                    self.mode = Mode::Osc(s, false);
                }
            }
            Mode::Skip(esc) => {
                if !(b == 0x07 || (esc && b == b'\\')) {
                    self.mode = Mode::Skip(b == 0x1b);
                }
            }
            Mode::Charset => {}
        }
    }

    fn params(p: &str) -> Vec<usize> {
        p.trim_start_matches(['?', '>', '<', '=']).split(';').map(|x| x.parse().unwrap_or(0)).collect()
    }

    fn csi(&mut self, p: &str, f: char) {
        let ps = Self::params(p);
        let n = ps.first().copied().unwrap_or(0).max(1);
        let top = self.top();
        match f {
            'A' => self.row = self.row.saturating_sub(n).max(top),
            'B' | 'e' => self.row = (self.row + n).min(self.lines.len() - 1),
            'C' | 'a' => self.col = (self.col + n).min(self.cols - 1),
            'D' => self.col = self.col.saturating_sub(n),
            'E' => {
                self.row = (self.row + n).min(self.lines.len() - 1);
                self.col = 0;
            }
            'F' => {
                self.row = self.row.saturating_sub(n).max(top);
                self.col = 0;
            }
            'G' | '`' => self.col = (n - 1).min(self.cols - 1),
            'd' => self.goto(n - 1, self.col),
            'H' | 'f' => {
                let c = ps.get(1).copied().unwrap_or(0).max(1);
                self.goto(n - 1, c - 1);
            }
            'J' => match ps.first().copied().unwrap_or(0) {
                0 => {
                    self.erase_line_from(self.col);
                    self.lines.truncate(self.row + 1);
                }
                1 => {
                    for r in top..self.row {
                        self.lines[r] = Row::default();
                    }
                    self.erase_line_to(self.col);
                }
                _ => self.clear_all(),
            },
            'K' => match ps.first().copied().unwrap_or(0) {
                0 => self.erase_line_from(self.col),
                1 => self.erase_line_to(self.col),
                _ => self.lines[self.row] = Row::default(),
            },
            'X' => {
                let l = &mut self.lines[self.row].cells;
                for c in l.iter_mut().skip(self.col).take(n) {
                    *c = ' ';
                }
            }
            'P' => {
                let l = &mut self.lines[self.row].cells;
                if self.col < l.len() {
                    let end = (self.col + n).min(l.len());
                    l.drain(self.col..end);
                }
            }
            '@' => {
                let l = &mut self.lines[self.row].cells;
                if self.col <= l.len() {
                    for _ in 0..n {
                        l.insert(self.col, ' ');
                    }
                    l.truncate(self.cols);
                }
            }
            's' => self.saved = (self.row.saturating_sub(top), self.col),
            'u' => self.restore(),
            'h' | 'l' if p.starts_with('?') => {
                let on = f == 'h';
                for m in &ps {
                    match m {
                        2004 => self.bracketed_paste = on,
                        // The alternate screen: a fresh page either way.
                        1049 | 47 | 1047 => self.clear_all(),
                        _ => {}
                    }
                }
            }
            _ => {}
        }
    }

    fn osc(&mut self, s: &str) {
        // OSC 8 ; params ; URI  (an empty URI ends the link).
        if let Some(rest) = s.strip_prefix("8;") {
            if let Some((_, uri)) = rest.split_once(';') {
                if !uri.is_empty() && !self.osc_links.iter().any(|l| l == uri) {
                    self.osc_links.push(uri.to_string());
                }
            }
        }
    }

    fn goto(&mut self, r: usize, c: usize) {
        let target = self.top() + r.min(self.rows - 1);
        while self.lines.len() <= target {
            self.lines.push(Row::default());
        }
        self.row = target;
        self.col = c.min(self.cols - 1);
    }

    fn restore(&mut self) {
        let (r, c) = self.saved;
        self.goto(r, c);
    }

    fn clear_all(&mut self) {
        let top = self.top();
        self.lines.truncate(top);
        self.lines.push(Row::default());
        self.row = self.lines.len() - 1;
        self.col = 0;
    }

    fn erase_line_from(&mut self, c: usize) {
        let l = &mut self.lines[self.row];
        l.cells.truncate(c);
        l.wrapped = false;
    }

    fn erase_line_to(&mut self, c: usize) {
        let l = &mut self.lines[self.row].cells;
        for x in l.iter_mut().take(c + 1) {
            *x = ' ';
        }
    }

    fn line_feed(&mut self) {
        self.row += 1;
        if self.row >= self.lines.len() {
            self.lines.push(Row::default());
            let excess = self.lines.len().saturating_sub(self.rows + SCROLLBACK);
            if excess > 0 {
                self.lines.drain(..excess);
                self.row -= excess;
            }
        }
    }

    fn put(&mut self, c: char) {
        if self.col >= self.cols {
            self.lines[self.row].wrapped = true;
            self.line_feed();
            self.col = 0;
        }
        let l = &mut self.lines[self.row].cells;
        while l.len() < self.col {
            l.push(' ');
        }
        if self.col < l.len() {
            l[self.col] = c;
        } else {
            l.push(c);
        }
        self.col += 1;
    }

    /// The http(s) links on screen: OSC 8 targets first, then URLs in the text
    /// (wrapped rows joined, so a long sign-in link counts once).
    pub fn links(&self) -> Vec<String> {
        let mut out = self.osc_links.clone();
        let mut logical = String::new();
        for (i, r) in self.lines.iter().enumerate() {
            logical.extend(r.cells.iter());
            let last = i + 1 == self.lines.len();
            if !r.wrapped || last {
                for u in urls_in(&logical) {
                    if !out.contains(&u) {
                        out.push(u);
                    }
                }
                logical.clear();
            }
        }
        out
    }

    /// The link a row shows (part of), for a click on that row.
    pub fn link_at_row(&self, row: usize) -> Option<String> {
        if row >= self.lines.len() {
            return None;
        }
        let mut start = row;
        while start > 0 && self.lines[start - 1].wrapped {
            start -= 1;
        }
        let mut end = row;
        while end + 1 < self.lines.len() && self.lines[end].wrapped {
            end += 1;
        }
        let text: String = self.lines[start..=end].iter().flat_map(|r| r.cells.iter()).collect();
        urls_in(&text).into_iter().next()
    }
}

/// http(s) URLs in a text (up to whitespace; trailing punctuation dropped).
pub fn urls_in(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut rest = text;
    while let Some(i) = rest.find("http") {
        let tail = &rest[i..];
        if tail.starts_with("https://") || tail.starts_with("http://") {
            let end = tail.find(|c: char| c.is_whitespace() || c == '"' || c == '<' || c == '>').unwrap_or(tail.len());
            let url = tail[..end].trim_end_matches(['.', ',', ')', ']', ';', ':', '\'']);
            if url.len() > "https://".len() {
                out.push(url.to_string());
            }
            rest = &tail[end.max(1)..];
        } else {
            rest = &tail[4..];
        }
    }
    out
}

/// A key typed into the terminal → the bytes to write (xterm conventions).
/// `key` is GPUI's key name, `key_char` what it types; None = not for the
/// terminal (e.g. Cmd shortcuts).
pub fn key_bytes(key: &str, key_char: Option<&str>, ctrl: bool, alt: bool, platform: bool) -> Option<Vec<u8>> {
    if platform {
        return None;
    }
    let named: Option<&[u8]> = match key {
        "enter" => Some(b"\r"),
        "backspace" => Some(b"\x7f"),
        "tab" => Some(b"\t"),
        "escape" => Some(b"\x1b"),
        "up" => Some(b"\x1b[A"),
        "down" => Some(b"\x1b[B"),
        "right" => Some(b"\x1b[C"),
        "left" => Some(b"\x1b[D"),
        "home" => Some(b"\x1b[H"),
        "end" => Some(b"\x1b[F"),
        "delete" => Some(b"\x1b[3~"),
        "pageup" => Some(b"\x1b[5~"),
        "pagedown" => Some(b"\x1b[6~"),
        _ => None,
    };
    if let Some(b) = named {
        return Some(b.to_vec());
    }
    if ctrl {
        let mut cs = key.chars();
        if let (Some(c), None) = (cs.next(), cs.next()) {
            let c = c.to_ascii_lowercase();
            if c.is_ascii_lowercase() {
                return Some(vec![c as u8 - b'a' + 1]);
            }
        }
        return None;
    }
    let text = key_char.filter(|s| !s.is_empty())?;
    let mut out = Vec::new();
    if alt {
        out.push(0x1b);
    }
    out.extend_from_slice(text.as_bytes());
    Some(out)
}

/// Pasted text as the terminal sends it (bracketed when the program asked).
pub fn paste_bytes(text: &str, bracketed: bool) -> Vec<u8> {
    let t = text.replace("\r\n", "\r").replace('\n', "\r");
    if bracketed {
        format!("\x1b[200~{t}\x1b[201~").into_bytes()
    } else {
        t.into_bytes()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plain_lines_cr_lf_and_utf8_split_across_reads() {
        let mut s = Screen::new(40, 5);
        let text = "Xin chào – tiếng Việt ⌘ 🚀\r\n";
        let bytes = text.as_bytes();
        // Split inside a multi-byte character.
        let cut = text.find('ế').unwrap() + 1;
        s.feed(&bytes[..cut]);
        s.feed(&bytes[cut..]);
        s.feed(b"second\rSE");
        assert_eq!(s.text(), "Xin chào – tiếng Việt ⌘ 🚀\nSEcond");
    }

    #[test]
    fn colours_dropped_and_ink_redraw_replaces_lines() {
        let mut s = Screen::new(60, 10);
        s.feed(b"\x1b[1m\x1b[32mWelcome\x1b[0m\r\nWaiting\xe2\x80\xa6\r\n");
        // Ink: cursor up 1 + erase line, then the new frame.
        s.feed(b"\x1b[1A\x1b[2K\x1b[GLogin successful.\r\n");
        assert_eq!(s.text(), "Welcome\nLogin successful.");
    }

    #[test]
    fn erase_and_clear() {
        let mut s = Screen::new(20, 4);
        s.feed(b"abcdef\x1b[3D\x1b[K!");
        assert_eq!(s.text(), "abc!");
        s.feed(b"\x1b[2J\x1b[Hfresh");
        assert_eq!(s.text().lines().last(), Some("fresh"));
        s.feed(b"\x1b[?1049h");
        assert!(s.lines().last().unwrap().text().is_empty());
    }

    #[test]
    fn wrapped_link_found_once_osc8_too() {
        let mut s = Screen::new(20, 6);
        let url = "https://claude.ai/oauth/authorize?code=true&state=xyz";
        s.feed(format!("Visit: {url}\r\nok\r\n").as_bytes());
        assert_eq!(s.links(), vec![url.to_string()]);
        assert_eq!(s.link_at_row(1).as_deref(), Some(url));
        assert_eq!(s.link_at_row(s.lines().len() - 2), None);
        s.feed(b"\x1b]8;;https://example.com/x\x07here\x1b]8;;\x07\r\n");
        assert_eq!(s.links()[0], "https://example.com/x");
        assert!(s.text().contains("here"));
    }

    #[test]
    fn bracketed_paste_mode_and_keys() {
        let mut s = Screen::new(20, 4);
        s.feed(b"\x1b[?2004h");
        assert!(s.bracketed_paste);
        assert_eq!(paste_bytes("a\nb", true), b"\x1b[200~a\rb\x1b[201~");
        assert_eq!(key_bytes("enter", None, false, false, false), Some(b"\r".to_vec()));
        assert_eq!(key_bytes("c", Some("c"), true, false, false), Some(vec![3]));
        assert_eq!(key_bytes("v", Some("v"), false, false, true), None);
        assert_eq!(key_bytes("ê", Some("ê"), false, false, false), Some("ê".as_bytes().to_vec()));
        assert_eq!(key_bytes("up", None, false, false, false), Some(b"\x1b[A".to_vec()));
    }

    #[test]
    fn scrollback_is_capped() {
        let mut s = Screen::new(20, 4);
        for i in 0..2000 {
            s.feed(format!("line {i}\r\n").as_bytes());
        }
        assert!(s.lines().len() <= 4 + SCROLLBACK);
        assert!(s.text().ends_with("line 1999"));
    }
}
