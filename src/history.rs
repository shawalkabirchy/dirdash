//! Remembers which folders you visit, so they rank higher next time.
//!
//! Each visit adds 1 point. When it is used for ranking, the score is
//! multiplied by how recent the last visit was ("frecency" = frequency + recency):
//!   last hour x4, last day x2, last week x0.5, older x0.25.
//! These are the same weights zoxide uses (https://github.com/ajeetdsouza/zoxide/wiki/Algorithm).
//! When the total grows past a limit, every score shrinks by 10%, so old
//! habits fade and folders you stopped using eventually drop out.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

const MAX_TOTAL: f64 = 2000.0;

pub struct Visit {
    pub path: String,
    pub score: f64,
    pub last: u64,
}

impl Visit {
    pub fn frecency(&self, now: u64) -> f64 {
        let age = now.saturating_sub(self.last);
        let weight = match age {
            a if a < 3600 => 4.0,
            a if a < 86_400 => 2.0,
            a if a < 604_800 => 0.5,
            _ => 0.25,
        };
        self.score * weight
    }
}

pub struct History {
    file: PathBuf,
    pub visits: Vec<Visit>,
}

pub fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

impl History {
    /// File format: one visit per line, `score<TAB>last-visit-unix-time<TAB>path`.
    pub fn load(file: &Path) -> History {
        let visits = fs::read_to_string(file)
            .unwrap_or_default()
            .lines()
            .filter_map(|line| {
                let mut parts = line.splitn(3, '\t');
                Some(Visit {
                    score: parts.next()?.parse().ok()?,
                    last: parts.next()?.parse().ok()?,
                    path: parts.next()?.to_string(),
                })
            })
            .collect();
        History { file: file.to_path_buf(), visits }
    }

    pub fn add(&mut self, path: &str, now: u64) {
        let path = path.trim_end_matches('\\');
        if !path.contains('\\') {
            return; // a bare drive like "C:" is not worth remembering
        }
        let lower = path.to_lowercase();
        match self.visits.iter_mut().find(|v| v.path.to_lowercase() == lower) {
            Some(v) => {
                v.score += 1.0;
                v.last = now;
                v.path = path.to_string();
            }
            None => self.visits.push(Visit { path: path.to_string(), score: 1.0, last: now }),
        }
        let total: f64 = self.visits.iter().map(|v| v.score).sum();
        if total > MAX_TOTAL {
            for v in &mut self.visits {
                v.score *= 0.9;
            }
            self.visits.retain(|v| v.score >= 1.0);
        }
    }

    pub fn save(&self) -> io::Result<()> {
        let mut text = String::new();
        for v in &self.visits {
            text.push_str(&format!("{:.3}\t{}\t{}\n", v.score, v.last, v.path));
        }
        let tmp = self.file.with_extension("tmp");
        fs::write(&tmp, text)?;
        fs::rename(&tmp, &self.file)
    }
}
