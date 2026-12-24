//! Line-by-line differences between the branch version (HEAD) and the
//! editor text, for the gutter.
//!
//! Myers' algorithm ("An O(ND) Difference Algorithm", 1986), after removing
//! the lines common to the start and the end. Beyond a certain number of
//! differences, the middle part is marked modified as one block: the gutter
//! stays correct, only less precise.

use std::ops::Range;

/// Maximum number of differing lines we try to match.
const MAX_EDITS: usize = 1000;

/// A block of changed lines (line indices from 0).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Hunk {
    /// Lines of the branch version.
    pub old: Range<usize>,
    /// Lines of the editor text.
    pub new: Range<usize>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HunkKind {
    /// Added lines.
    Added,
    /// Replaced lines.
    Modified,
    /// Deleted lines, between two editor lines.
    Deleted,
}

impl Hunk {
    pub fn kind(&self) -> HunkKind {
        match (self.old.is_empty(), self.new.is_empty()) {
            (true, _) => HunkKind::Added,
            (false, true) => HunkKind::Deleted,
            (false, false) => HunkKind::Modified,
        }
    }

    /// Lines of the branch version that this block replaces.
    pub fn old_lines<'a>(&self, old_text: &'a str) -> Vec<&'a str> {
        old_text
            .split('\n')
            .skip(self.old.start)
            .take(self.old.len())
            .collect()
    }
}

/// Difference blocks, in text order.
pub fn hunks(old_text: &str, new_text: &str) -> Vec<Hunk> {
    let a: Vec<&str> = old_text.split('\n').collect();
    let b: Vec<&str> = new_text.split('\n').collect();
    let prefix = a.iter().zip(&b).take_while(|(x, y)| x == y).count();
    let suffix = a[prefix..]
        .iter()
        .rev()
        .zip(b[prefix..].iter().rev())
        .take_while(|(x, y)| x == y)
        .count();
    let (a_mid, b_mid) = (&a[prefix..a.len() - suffix], &b[prefix..b.len() - suffix]);
    if a_mid.is_empty() && b_mid.is_empty() {
        return Vec::new();
    }
    let pairs = common_lines(a_mid, b_mid).unwrap_or_default();
    let mut out = Vec::new();
    let (mut x0, mut y0) = (0, 0);
    for (x, y) in pairs
        .into_iter()
        .chain(std::iter::once((a_mid.len(), b_mid.len())))
    {
        if x > x0 || y > y0 {
            out.push(Hunk {
                old: prefix + x0..prefix + x,
                new: prefix + y0..prefix + y,
            });
        }
        (x0, y0) = (x + 1, y + 1);
    }
    out
}

/// Matched lines `(index in a, index in b)`, increasing; `None` beyond
/// [`MAX_EDITS`] differences.
fn common_lines(a: &[&str], b: &[&str]) -> Option<Vec<(usize, usize)>> {
    let (n, m) = (a.len() as isize, b.len() as isize);
    let max = (n + m) as usize;
    let limit = max.min(MAX_EDITS);
    let off = max as isize + 1;
    let mut v = vec![0isize; 2 * max + 3];
    // For each d, the state of v on diagonals -d..=d before step d.
    let mut trace: Vec<Vec<isize>> = Vec::new();
    let at = |v: &[isize], k: isize| v[(k + off) as usize];
    for d in 0..=limit as isize {
        trace.push(v[(off - d - 1) as usize..=(off + d + 1) as usize].to_vec());
        let mut k = -d;
        while k <= d {
            let mut x = if k == -d || (k != d && at(&v, k - 1) < at(&v, k + 1)) {
                at(&v, k + 1)
            } else {
                at(&v, k - 1) + 1
            };
            let mut y = x - k;
            while x < n && y < m && a[x as usize] == b[y as usize] {
                x += 1;
                y += 1;
            }
            v[(k + off) as usize] = x;
            if x >= n && y >= m {
                return Some(backtrack(&trace, n, m));
            }
            k += 2;
        }
    }
    None
}

fn backtrack(trace: &[Vec<isize>], n: isize, m: isize) -> Vec<(usize, usize)> {
    let mut pairs = Vec::new();
    let (mut x, mut y) = (n, m);
    for (d, v) in trace.iter().enumerate().rev() {
        let d = d as isize;
        // `v` covers diagonals -d-1..=d+1.
        let at = |k: isize| v[(k + d + 1) as usize];
        let k = x - y;
        let prev_k = if k == -d || (k != d && at(k - 1) < at(k + 1)) {
            k + 1
        } else {
            k - 1
        };
        let prev_x = at(prev_k);
        let prev_y = prev_x - prev_k;
        while x > prev_x && y > prev_y && x > 0 && y > 0 {
            pairs.push(((x - 1) as usize, (y - 1) as usize));
            x -= 1;
            y -= 1;
        }
        if d > 0 {
            (x, y) = (prev_x, prev_y);
        }
    }
    pairs.reverse();
    pairs
}

/// Editor text where the block gets back the branch lines.
pub fn revert(new_text: &str, old_text: &str, hunk: &Hunk) -> String {
    let mut lines: Vec<&str> = new_text.split('\n').collect();
    let end = hunk.new.end.min(lines.len());
    let start = hunk.new.start.min(end);
    lines.splice(start..end, hunk.old_lines(old_text));
    lines.join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kinds(old: &str, new: &str) -> Vec<(HunkKind, Range<usize>)> {
        hunks(old, new)
            .into_iter()
            .map(|h| (h.kind(), h.new))
            .collect()
    }

    #[test]
    fn identical() {
        assert!(hunks("a\nb\n", "a\nb\n").is_empty());
        assert!(hunks("", "").is_empty());
    }

    #[test]
    fn added_modified_deleted() {
        assert_eq!(kinds("a\nb\n", "a\nx\nb\n"), [(HunkKind::Added, 1..2)]);
        assert_eq!(kinds("a\nb\nc", "a\nB\nc"), [(HunkKind::Modified, 1..2)]);
        assert_eq!(kinds("a\nb\nc", "a\nc"), [(HunkKind::Deleted, 1..1)]);
        assert_eq!(kinds("a\nb", "b"), [(HunkKind::Deleted, 0..0)]);
        assert_eq!(kinds("a", "a\nb\nc"), [(HunkKind::Added, 1..3)]);
    }

    #[test]
    fn several_hunks() {
        let old = "1\n2\n3\n4\n5\n6\n7\n8";
        let new = "0\n1\n2\nx\n4\n5\n7\n8\n9";
        assert_eq!(
            kinds(old, new),
            [
                (HunkKind::Added, 0..1),
                (HunkKind::Modified, 3..4),
                (HunkKind::Deleted, 6..6),
                (HunkKind::Added, 8..9),
            ]
        );
    }

    #[test]
    fn revert_each_hunk() {
        let old = "1\n2\n3\n4\n5\n6\n7\n8";
        let new = "0\n1\n2\nx\ny\n4\n5\n7\n8\n9";
        // Reverting each block, from last to first, gives back the original.
        let mut text = new.to_owned();
        for h in hunks(old, new).iter().rev() {
            text = revert(&text, old, h);
        }
        assert_eq!(text, old);
        // A single block: only it changes.
        let h = &hunks(old, new)[1];
        assert_eq!(h.old_lines(old), ["3"]);
        assert_eq!(revert(new, old, h), "0\n1\n2\n3\n4\n5\n7\n8\n9");
    }

    #[test]
    fn minimal_on_moves() {
        // Myers finds the longest matching.
        let pairs = common_lines(
            &["a", "b", "c", "a", "b", "b", "a"],
            &["c", "b", "a", "b", "a", "c"],
        )
        .unwrap();
        assert_eq!(pairs.len(), 4);
    }

    #[test]
    fn too_many_edits_is_one_block() {
        let old: String = (0..3000).map(|i| format!("a{i}\n")).collect();
        let new: String = (0..3000).map(|i| format!("b{i}\n")).collect();
        let h = hunks(&old, &new);
        assert_eq!(h.len(), 1);
        assert_eq!(h[0].kind(), HunkKind::Modified);
        assert_eq!(revert(&new, &old, &h[0]), old);
    }
}
