//! Traceability is independent of an analyst's prose. Count exact source
//! references, without assuming that a linked requirement is satisfied.
use super::analysis::Report;
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;

#[derive(Clone, Debug)]
pub struct Outline {
    pub digest: String,
    pub lines: usize,
    pub parts: Vec<Section>,
}
#[derive(Clone, Debug)]
pub struct Section {
    pub line: usize,
    pub title: String,
    pub excerpt: String,
}

#[derive(Default)]
pub struct References {
    pub tasks: Vec<usize>,
    pub gaps: Vec<usize>,
}

impl Outline {
    pub fn read(text: &str) -> Self {
        let mut parts = Vec::new();
        let mut current = Section {
            line: 1,
            title: "Overview".into(),
            excerpt: String::new(),
        };
        let mut fence = None;
        let mut lines = 0;
        for line in text.lines() {
            lines += 1;
            let s = line.trim();
            if let Some(marker) = fence {
                if s.starts_with(marker) {
                    fence = None;
                    continue;
                }
            } else if s.starts_with("~~~") || s.starts_with("```") {
                fence = Some(&s[..3]);
                continue;
            } else {
                let heading = s.trim_start_matches('#');
                let depth = s.len() - heading.len();
                if (1..=6).contains(&depth)
                    && heading.starts_with(' ')
                    && !heading.trim().is_empty()
                {
                    let label = heading.trim().trim_end_matches('#').trim();
                    if !current.excerpt.is_empty() {
                        parts.push(current);
                    }
                    current = Section {
                        line: lines,
                        title: label.chars().take(160).collect(),
                        excerpt: String::new(),
                    };
                    continue;
                }
            }
            if !s.is_empty() && current.excerpt.len() < 360 {
                if !current.excerpt.is_empty() {
                    current.excerpt.push(' ');
                }
                current
                    .excerpt
                    .extend(s.chars().take(360 - current.excerpt.len()));
            }
        }
        if !current.excerpt.is_empty() || parts.is_empty() {
            parts.push(current);
        }
        Self {
            digest: format!("{:x}", Sha256::digest(text.as_bytes())),
            lines,
            parts,
        }
    }

    /// Allocate only entries that have evidence. A long document with an
    /// incomplete analysis can have many more sections than proposals.
    pub fn coverage(&self, report: Option<&Report>) -> BTreeMap<usize, References> {
        let mut refs = BTreeMap::<usize, References>::new();
        let at = |line| {
            self.parts
                .partition_point(|s| s.line <= line)
                .saturating_sub(1)
        };
        if let Some(r) = report.filter(|r| r.document == self.digest) {
            for (i, t) in r.tasks.iter().enumerate() {
                refs.entry(at(t.line)).or_default().tasks.push(i);
            }
            for (i, g) in r.gaps.iter().enumerate().filter(|(_, g)| g.line > 0) {
                refs.entry(at(g.line)).or_default().gaps.push(i);
            }
        }
        refs
    }
}
