//! Fuzzy matching for pickers (port of `src/renderer/src/fuzzy.ts`; shared
//! fixture `fuzzy.json`): a subsequence match scored by a small DP with
//! bonuses for runs, the start, and positions after a separator. A slash-free
//! query is tried on the basename first (+1000).
//!
//! Positions are char indices into the lower-cased target (JS: UTF-16 units;
//! the same for the BMP text paths and labels hold).

use serde::Serialize;

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct FuzzyMatch {
    pub score: i64,
    pub positions: Vec<usize>,
}

const CONSECUTIVE_BONUS: i64 = 6;
const START_BONUS: i64 = 10;
const BOUNDARY_BONUS: i64 = 9;
const BASENAME_BONUS: i64 = 1000;
const NEG: i64 = i64::MIN / 4;

fn is_boundary(c: char) -> bool {
    matches!(c, '/' | '\\' | '.' | '_' | '-' | ' ')
}

fn subsequence(q: &[char], s: &[char]) -> Option<FuzzyMatch> {
    let (n, m) = (q.len(), s.len());
    if n == 0 {
        return Some(FuzzyMatch { score: 0, positions: Vec::new() });
    }
    if n > m {
        return None;
    }
    let mut score = vec![NEG; m];
    let mut back: Vec<Vec<isize>> = vec![vec![-1; m]];
    for j in 0..m {
        if s[j] != q[0] {
            continue;
        }
        let mut bonus = 1;
        if j == 0 {
            bonus += START_BONUS;
        } else if is_boundary(s[j - 1]) {
            bonus += BOUNDARY_BONUS;
        }
        score[j] = bonus;
    }
    for &qc in &q[1..] {
        let qi = back.len();
        let mut cur = vec![NEG; m];
        let mut from = vec![-1isize; m];
        let (mut best_gap, mut best_gap_idx) = (NEG, -1isize);
        for j in qi..m {
            if j >= 2 && score[j - 2] > best_gap {
                best_gap = score[j - 2];
                best_gap_idx = (j - 2) as isize;
            }
            if s[j] != qc {
                continue;
            }
            let base = 1 + if is_boundary(s[j - 1]) { BOUNDARY_BONUS } else { 0 };
            let (mut best, mut best_from) = (NEG, -1isize);
            if score[j - 1] > NEG {
                best = score[j - 1] + base + CONSECUTIVE_BONUS;
                best_from = j as isize - 1;
            }
            if best_gap > NEG && best_gap + base > best {
                best = best_gap + base;
                best_from = best_gap_idx;
            }
            cur[j] = best;
            from[j] = best_from;
        }
        score = cur;
        back.push(from);
    }
    // First best position (strict `>` as in JS).
    let (mut end, mut best) = (None, NEG);
    for (j, &v) in score.iter().enumerate() {
        if v > best {
            best = v;
            end = Some(j);
        }
    }
    let end = end?;
    let mut positions = vec![0; n];
    let mut j = end as isize;
    for qi in (0..n).rev() {
        positions[qi] = j as usize;
        j = back[qi][j as usize];
    }
    Some(FuzzyMatch { score: best, positions })
}

pub fn fuzzy_match(query: &str, path: &str) -> Option<FuzzyMatch> {
    let q: Vec<char> = query.to_lowercase().chars().collect();
    if q.is_empty() {
        return Some(FuzzyMatch { score: 0, positions: Vec::new() });
    }
    let target: Vec<char> = path.to_lowercase().chars().collect();
    if !q.contains(&'/') {
        let base_start = target.iter().rposition(|&c| c == '/').map_or(0, |i| i + 1);
        if let Some(b) = subsequence(&q, &target[base_start..]) {
            return Some(FuzzyMatch { score: b.score + BASENAME_BONUS, positions: b.positions.iter().map(|p| p + base_start).collect() });
        }
    }
    subsequence(&q, &target)
}
