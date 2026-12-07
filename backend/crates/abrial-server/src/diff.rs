use abrial_core::json::json_str;

/// One line inside a unified `.AB` revision diff.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiffLine {
    /// `"same" | "add" | "remove"`
    pub kind: &'static str,
    pub old_line: Option<usize>,
    pub new_line: Option<usize>,
    pub text: String,
}

/// Complete line-by-line diff between two saved `.AB` revisions.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiffResult {
    pub from_rev: u64,
    pub to_rev: u64,
    pub added: usize,
    pub removed: usize,
    pub unchanged: usize,
    pub lines: Vec<DiffLine>,
}

impl DiffResult {
    pub fn to_json(&self) -> String {
        let lines_json: Vec<String> = self
            .lines
            .iter()
            .map(|l| {
                let ol = match l.old_line {
                    Some(n) => n.to_string(),
                    None => "null".to_string(),
                };
                let nl = match l.new_line {
                    Some(n) => n.to_string(),
                    None => "null".to_string(),
                };
                format!(
                    "{{\"kind\":{},\"old_line\":{},\"new_line\":{},\"text\":{}}}",
                    json_str(l.kind),
                    ol,
                    nl,
                    json_str(&l.text)
                )
            })
            .collect();
        format!(
            "{{\"from_rev\":{},\"to_rev\":{},\"added\":{},\"removed\":{},\"unchanged\":{},\"lines\":[{}]}}",
            self.from_rev,
            self.to_rev,
            self.added,
            self.removed,
            self.unchanged,
            lines_json.join(",")
        )
    }
}

/// Computes an exact LCS line diff between two `.AB` DDL texts (zero external dependencies).
pub fn diff_lines(from_rev: u64, old_text: &str, to_rev: u64, new_text: &str) -> DiffResult {
    let a: Vec<&str> = old_text.lines().collect();
    let b: Vec<&str> = new_text.lines().collect();

    // Trim matching prefix & suffix in O(N) so DP only covers changed regions.
    let mut prefix = 0usize;
    while prefix < a.len() && prefix < b.len() && a[prefix] == b[prefix] {
        prefix += 1;
    }
    let mut suffix = 0usize;
    while suffix < (a.len() - prefix)
        && suffix < (b.len() - prefix)
        && a[a.len() - 1 - suffix] == b[b.len() - 1 - suffix]
    {
        suffix += 1;
    }

    let mut lines = Vec::with_capacity(a.len().max(b.len()));
    let mut added = 0usize;
    let mut removed = 0usize;
    let mut unchanged = 0usize;

    for (idx, &txt) in a[..prefix].iter().enumerate() {
        lines.push(DiffLine {
            kind: "same",
            old_line: Some(idx + 1),
            new_line: Some(idx + 1),
            text: txt.to_string(),
        });
        unchanged += 1;
    }

    let a_mid = &a[prefix..a.len() - suffix];
    let b_mid = &b[prefix..b.len() - suffix];

    // Guard DP memory for huge snapshots (> 4M cells -> clean replace block fallback).
    if a_mid.len().saturating_mul(b_mid.len()) <= 4_000_000 {
        let m = a_mid.len();
        let n = b_mid.len();
        let cols = n + 1;
        let mut dp = vec![0u32; (m + 1) * cols];
        for i in (0..m).rev() {
            for j in (0..n).rev() {
                dp[i * cols + j] = if a_mid[i] == b_mid[j] {
                    dp[(i + 1) * cols + (j + 1)] + 1
                } else {
                    dp[(i + 1) * cols + j].max(dp[i * cols + (j + 1)])
                };
            }
        }
        let mut i = 0usize;
        let mut j = 0usize;
        while i < m && j < n {
            if a_mid[i] == b_mid[j] {
                lines.push(DiffLine {
                    kind: "same",
                    old_line: Some(prefix + i + 1),
                    new_line: Some(prefix + j + 1),
                    text: a_mid[i].to_string(),
                });
                unchanged += 1;
                i += 1;
                j += 1;
            } else if dp[(i + 1) * cols + j] >= dp[i * cols + (j + 1)] {
                lines.push(DiffLine {
                    kind: "remove",
                    old_line: Some(prefix + i + 1),
                    new_line: None,
                    text: a_mid[i].to_string(),
                });
                removed += 1;
                i += 1;
            } else {
                lines.push(DiffLine {
                    kind: "add",
                    old_line: None,
                    new_line: Some(prefix + j + 1),
                    text: b_mid[j].to_string(),
                });
                added += 1;
                j += 1;
            }
        }
        while i < m {
            lines.push(DiffLine {
                kind: "remove",
                old_line: Some(prefix + i + 1),
                new_line: None,
                text: a_mid[i].to_string(),
            });
            removed += 1;
            i += 1;
        }
        while j < n {
            lines.push(DiffLine {
                kind: "add",
                old_line: None,
                new_line: Some(prefix + j + 1),
                text: b_mid[j].to_string(),
            });
            added += 1;
            j += 1;
        }
    } else {
        for (i, &txt) in a_mid.iter().enumerate() {
            lines.push(DiffLine {
                kind: "remove",
                old_line: Some(prefix + i + 1),
                new_line: None,
                text: txt.to_string(),
            });
            removed += 1;
        }
        for (j, &txt) in b_mid.iter().enumerate() {
            lines.push(DiffLine {
                kind: "add",
                old_line: None,
                new_line: Some(prefix + j + 1),
                text: txt.to_string(),
            });
            added += 1;
        }
    }

    let a_suf_start = a.len() - suffix;
    let b_suf_start = b.len() - suffix;
    for k in 0..suffix {
        lines.push(DiffLine {
            kind: "same",
            old_line: Some(a_suf_start + k + 1),
            new_line: Some(b_suf_start + k + 1),
            text: a[a_suf_start + k].to_string(),
        });
        unchanged += 1;
    }

    DiffResult {
        from_rev,
        to_rev,
        added,
        removed,
        unchanged,
        lines,
    }
}
