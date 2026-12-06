//! Ranking: which folders match what you typed, and in what order.
//!
//! The rules, in plain words:
//!
//! 1. The LAST word you type must match the folder's own name, not just a
//!    parent folder. `proj` finds `D:\Projects`, but not the 5,000 folders
//!    that happen to live inside it. (zoxide uses the same rule.)
//! 2. Earlier words must appear earlier in the path, in order. `work api`
//!    finds `D:\Work\backend\api`. `d:` as the first word means "on drive D".
//! 3. How well the name matches gives the base score:
//!    exact (100) > starts with (85) > starts a word (70) > anywhere (55) > fuzzy (5-45).
//!    Fuzzy means the letters appear in order, so `gc` finds `General Claude`.
//! 4. Bonuses and penalties are added on top:
//!    + folders you visit often and recently (up to +60)
//!    + folders inside the one you are in right now (+25 direct child, +10 deeper,
//!      except at a drive root or your home folder, where "deeper" is too broad)
//!    + folders under your user folder (+5)
//!    - deeply buried folders (-2 per level past the 2nd, at most -20)
//!    - system or cache folders such as Program Files and AppData (-15),
//!      app-settings dot-folders such as .claude or .local (-20)

/// One folder that can be suggested.
pub struct Candidate {
    pub path: String,
    lower: String,
    /// Byte offset in `lower` where the folder's own name starts.
    name_start: usize,
    /// True when lowercasing kept every byte position, so `path` and `lower`
    /// can be compared index by index (used to spot camelCase words).
    aligned: bool,
    depth: u16,
    noisy: bool,
    hidden: bool,
    /// Raw visit score from history (about one point per visit).
    pub visits: f64,
    /// Visits weighted by how recently they happened.
    pub frecency: f64,
}

impl Candidate {
    /// Returns `None` for drive roots and empty paths: they are never suggested.
    pub fn new(path: String, visits: f64, frecency: f64) -> Option<Candidate> {
        let path = path.trim_end_matches('\\').to_string();
        let lower = path.to_lowercase();
        let name_start = lower.rfind('\\')? + 1;
        if name_start >= lower.len() {
            return None;
        }
        let depth = lower.matches('\\').count() as u16;
        let segments: Vec<&str> = lower.split('\\').collect();
        let top = segments.get(1).copied().unwrap_or("");
        let noisy = matches!(top, "windows" | "program files" | "program files (x86)" | "programdata")
            || segments.contains(&"appdata");
        let hidden = segments.iter().skip(1).any(|s| s.starts_with('.'));
        Some(Candidate {
            aligned: path.len() == lower.len(),
            path,
            lower,
            name_start,
            depth,
            noisy,
            hidden,
            visits,
            frecency,
        })
    }

    pub fn lower(&self) -> &str {
        &self.lower
    }

    fn name(&self) -> &str {
        &self.lower[self.name_start..]
    }

    /// The folder name in its original letter case, when it lines up with `lower`.
    fn orig_name(&self) -> Option<&str> {
        if self.aligned && self.path.is_char_boundary(self.name_start) {
            Some(&self.path[self.name_start..])
        } else {
            None
        }
    }

    /// The whole path in its original letter case, when it lines up with `lower`.
    fn orig_path(&self) -> Option<&str> {
        self.aligned.then_some(self.path.as_str())
    }
}

/// Where you are right now, used for the "nearby" bonus.
pub struct Context {
    cwd: String,
    cwd_prefix: String,
    cwd_depth: u16,
    home_prefix: String,
}

impl Context {
    pub fn new(cwd: &str, home: &str) -> Context {
        let cwd = cwd.trim_end_matches('\\').to_lowercase();
        let home = home.trim_end_matches('\\').to_lowercase();
        Context {
            cwd_prefix: format!("{cwd}\\"),
            cwd_depth: cwd.matches('\\').count() as u16,
            cwd,
            home_prefix: if home.is_empty() { String::new() } else { format!("{home}\\") },
        }
    }
}

/// What you typed, split into words.
#[derive(Debug, Default)]
pub struct Query {
    drive: Option<String>,
    terms: Vec<String>,
}

impl Query {
    pub fn parse(text: &str) -> Query {
        let lower = text.to_lowercase().replace('/', "\\");
        let mut words: Vec<String> = lower
            .split(|c: char| c.is_whitespace() || c == '\\')
            .map(|w| w.trim_matches(|c| c == '"' || c == '\''))
            .filter(|w| !w.is_empty())
            .map(String::from)
            .collect();
        let mut drive = None;
        if let Some(first) = words.first() {
            let b = first.as_bytes();
            if b.len() == 2 && b[1] == b':' && b[0].is_ascii_alphabetic() {
                drive = Some(format!("{first}\\"));
                words.remove(0);
            }
        }
        Query { drive, terms: words }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MatchKind {
    Exact,
    Prefix,
    WordStart,
    Substring,
    Fuzzy,
    /// Empty query: a folder you visited before.
    Recent,
    /// Empty query: a folder right inside where you are.
    Nearby,
    /// Only a drive was typed (`d:`): a top-level folder of that drive.
    DriveTop,
}

impl MatchKind {
    pub fn label(self) -> &'static str {
        match self {
            MatchKind::Exact => "exact",
            MatchKind::Prefix => "starts-with",
            MatchKind::WordStart => "word-start",
            MatchKind::Substring => "contains",
            MatchKind::Fuzzy => "fuzzy",
            MatchKind::Recent => "recent",
            MatchKind::Nearby => "nearby",
            MatchKind::DriveTop => "drive-top",
        }
    }
}

/// A matching folder with its score, broken down so it can be explained.
#[derive(Clone, Debug)]
pub struct Scored {
    pub idx: usize,
    pub total: i32,
    pub kind: MatchKind,
    pub base: i32,
    pub extra_words: i32,
    pub visit_bonus: i32,
    pub place_bonus: i32,
    pub depth_penalty: i32,
    pub noise_penalty: i32,
}

/// Scores every candidate and returns the best `limit`, plus how many matched in total.
pub fn rank(cands: &[Candidate], query: &Query, ctx: &Context, limit: usize) -> (Vec<Scored>, usize) {
    let mut hits: Vec<Scored> = cands
        .iter()
        .enumerate()
        .filter_map(|(idx, c)| score(c, query, ctx).map(|s| Scored { idx, ..s }))
        .collect();
    let total = hits.len();
    let order = |a: &Scored, b: &Scored| {
        let (pa, pb) = (&cands[a.idx].path, &cands[b.idx].path);
        b.total.cmp(&a.total).then(pa.len().cmp(&pb.len())).then(pa.cmp(pb))
    };
    if limit > 0 && hits.len() > limit {
        hits.select_nth_unstable_by(limit, order);
        hits.truncate(limit);
    }
    hits.sort_unstable_by(order);
    (hits, total)
}

fn score(c: &Candidate, q: &Query, ctx: &Context) -> Option<Scored> {
    if c.lower == ctx.cwd {
        return None; // you are already there
    }
    if let Some(drive) = &q.drive {
        if !c.lower.starts_with(drive.as_str()) {
            return None;
        }
    }
    let under_cwd = c.lower.starts_with(&ctx.cwd_prefix);
    let direct_child = under_cwd && c.depth == ctx.cwd_depth + 1;

    let (kind, base, extra_words) = match q.terms.split_last() {
        None if q.drive.is_some() => {
            if c.depth == 1 {
                (MatchKind::DriveTop, 50, 0)
            } else if c.frecency > 0.0 {
                (MatchKind::Recent, 30, 0)
            } else {
                return None;
            }
        }
        None => {
            if c.frecency > 0.0 {
                (MatchKind::Recent, 30, 0)
            } else if direct_child {
                (MatchKind::Nearby, 20, 0)
            } else {
                return None;
            }
        }
        Some((last, rest)) => {
            // Earlier words: in order, anywhere in the path. +8 each when the
            // word starts a word ("gen" in "General"), -5 when it is buried in
            // one ("gen" in "Agency").
            let mut pos = q.drive.as_ref().map_or(0, |d| d.len());
            let mut words_bonus = 0;
            let mut all_in_name = !rest.is_empty();
            for word in rest {
                let (at, starts_word) = find_word(&c.lower, pos, word, c.orig_path())?;
                words_bonus += if starts_word { 8 } else { -5 };
                all_in_name &= at >= c.name_start;
                pos = at + word.len();
            }
            // Last word: inside the folder's own name, after any earlier word.
            let from = pos.saturating_sub(c.name_start);
            let (kind, base) = match_name(last, c.name(), from, c.orig_name())?;
            // Every word landed in the name itself: "gen cla" -> "General Claude".
            if all_in_name {
                words_bonus += 25;
            }
            (kind, base, words_bonus)
        }
    };

    let visit_bonus = if c.frecency > 0.0 {
        ((1.0 + c.frecency).ln() * 15.0).round().min(60.0) as i32
    } else {
        0
    };
    let place_bonus = if direct_child {
        25
    } else if under_cwd && ctx.cwd_depth > 0 && ctx.cwd_prefix != ctx.home_prefix {
        10 // (at a drive root or in your home folder, "somewhere inside" is too broad to mean much)
    } else if !ctx.home_prefix.is_empty() && c.lower.starts_with(&ctx.home_prefix) {
        5
    } else {
        0
    };
    let depth_penalty = (2 * (c.depth as i32 - 2)).clamp(0, 20);
    let noise_penalty = if c.noisy { 15 } else { 0 } + if c.hidden { 20 } else { 0 };

    Some(Scored {
        idx: 0,
        total: base + extra_words + visit_bonus + place_bonus - depth_penalty - noise_penalty,
        kind,
        base,
        extra_words,
        visit_bonus,
        place_bonus,
        depth_penalty,
        noise_penalty,
    })
}

/// How well `word` matches the folder `name`, searching from byte `from` on.
fn match_name(word: &str, name: &str, from: usize, orig: Option<&str>) -> Option<(MatchKind, i32)> {
    // Bonus up to +10 when the word covers more of the name ("proj" vs "my-old-projection-tests").
    let coverage = ((10 * word.len()) / name.len().max(1)).min(10) as i32;
    if from == 0 {
        if name == word {
            return Some((MatchKind::Exact, 100));
        }
        if name.starts_with(word) {
            return Some((MatchKind::Prefix, 85 + coverage));
        }
    }
    let mut found = false;
    for (i, _) in name[from..].match_indices(word) {
        if is_word_start(name, from + i, orig) {
            return Some((MatchKind::WordStart, 70 + coverage));
        }
        found = true;
    }
    if found {
        return Some((MatchKind::Substring, 55 + coverage));
    }
    if from == 0 {
        return fuzzy(word, name, orig).map(|s| (MatchKind::Fuzzy, s));
    }
    None
}

/// Finds `word` in `text` from byte `from` on, preferring a place where it
/// starts a word. Returns the position and whether it starts a word there.
fn find_word(text: &str, from: usize, word: &str, orig: Option<&str>) -> Option<(usize, bool)> {
    let mut first = None;
    for (i, _) in text[from..].match_indices(word) {
        if is_word_start(text, from + i, orig) {
            return Some((from + i, true));
        }
        first.get_or_insert(from + i);
    }
    first.map(|at| (at, false))
}

/// True if a word starts at byte `at`: after a space/dash/dot/bracket,
/// at a letter/digit change ("v2", "2024notes"), or at a camelCase hump.
fn is_word_start(name: &str, at: usize, orig: Option<&str>) -> bool {
    let (Some(prev), Some(cur)) = (name[..at].chars().next_back(), name[at..].chars().next()) else {
        return true;
    };
    if !prev.is_alphanumeric() || prev.is_alphabetic() != cur.is_alphabetic() {
        return true;
    }
    if let Some(o) = orig.filter(|o| o.is_char_boundary(at)) {
        if let (Some(p), Some(c)) = (o[..at].chars().next_back(), o[at..].chars().next()) {
            return p.is_lowercase() && c.is_uppercase();
        }
    }
    false
}

/// Letters of `word` appear in order in `name`, the first one starting a word.
/// Rewards letters that start words and letters that sit next to each other.
fn fuzzy(word: &str, name: &str, orig: Option<&str>) -> Option<i32> {
    let want: Vec<char> = word.chars().collect();
    if want.len() < 2 {
        return None;
    }
    let (mut k, mut score, mut gaps) = (0usize, 15i32, 0i32);
    let mut prev_end: Option<usize> = None;
    for (i, ch) in name.char_indices() {
        if k == want.len() {
            break;
        }
        if ch != want[k] {
            if prev_end.is_some() {
                gaps += 1;
            }
            continue;
        }
        let starts_word = is_word_start(name, i, orig);
        if k == 0 && !starts_word {
            continue;
        }
        if starts_word {
            score += 10;
        }
        if prev_end == Some(i) {
            score += 5;
        }
        prev_end = Some(i + ch.len_utf8());
        k += 1;
    }
    (k == want.len()).then(|| (score - gaps.min(15)).clamp(5, 45))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cands(paths: &[&str]) -> Vec<Candidate> {
        paths.iter().filter_map(|p| Candidate::new(p.to_string(), 0.0, 0.0)).collect()
    }

    fn top(cands: &[Candidate], query: &str, cwd: &str) -> Vec<String> {
        let ctx = Context::new(cwd, r"C:\Users\me");
        let (hits, _) = rank(cands, &Query::parse(query), &ctx, 10);
        hits.iter().map(|h| cands[h.idx].path.clone()).collect()
    }

    #[test]
    fn last_word_must_match_the_folder_name() {
        let c = cands(&[r"D:\Projects", r"D:\Projects\website", r"D:\Projects\website\src"]);
        assert_eq!(top(&c, "proj", r"C:\"), vec![r"D:\Projects"]);
    }

    #[test]
    fn exact_beats_prefix_beats_word_beats_substring_beats_fuzzy() {
        let c = cands(&[
            r"D:\a\xxprojxx",
            r"D:\a\my-proj-notes",
            r"D:\a\projects",
            r"D:\a\proj",
            r"D:\a\p-r-o-j",
        ]);
        assert_eq!(
            top(&c, "proj", r"C:\"),
            vec![r"D:\a\proj", r"D:\a\projects", r"D:\a\my-proj-notes", r"D:\a\xxprojxx", r"D:\a\p-r-o-j"]
        );
    }

    #[test]
    fn camel_case_counts_as_a_word_start() {
        let c = cands(&[r"D:\a\xprojx", r"D:\a\MyProjects"]);
        assert_eq!(top(&c, "proj", r"C:\")[0], r"D:\a\MyProjects");
    }

    #[test]
    fn earlier_words_narrow_by_parent() {
        let c = cands(&[r"D:\Work\backend\api", r"D:\Home\api", r"D:\Work\api-old"]);
        assert_eq!(top(&c, "work api", r"C:\"), vec![r"D:\Work\backend\api", r"D:\Work\api-old"]);
    }

    #[test]
    fn several_words_can_match_inside_one_name() {
        let c = cands(&[r"D:\General Claude", r"D:\General\stuff"]);
        assert_eq!(top(&c, "gen cla", r"C:\"), vec![r"D:\General Claude"]);
    }

    #[test]
    fn earlier_words_count_more_at_word_starts() {
        let c = cands(&[r"D:\Code\Agency\claudebuilds", r"D:\General Claude"]);
        assert_eq!(top(&c, "gen cla", r"C:\")[0], r"D:\General Claude");
    }

    #[test]
    fn words_describing_one_name_beat_a_nested_folder() {
        let c = cands(&[r"D:\Console Log Studio\Portfolio\studio", r"D:\Console Log Studio"]);
        assert_eq!(top(&c, "cons log stu", r"C:\")[0], r"D:\Console Log Studio");
    }

    #[test]
    fn drive_word_filters_by_drive() {
        let c = cands(&[r"C:\Projects", r"D:\Projects"]);
        assert_eq!(top(&c, "d: proj", r"C:\"), vec![r"D:\Projects"]);
        assert_eq!(top(&c, r"d:\proj", r"C:\"), vec![r"D:\Projects"]);
    }

    #[test]
    fn drive_alone_lists_its_top_folders() {
        let c = cands(&[r"D:\Games", r"D:\Games\Steam", r"C:\Users"]);
        assert_eq!(top(&c, "d:", r"C:\"), vec![r"D:\Games"]);
    }

    #[test]
    fn initials_match_fuzzily() {
        let c = cands(&[r"D:\gxxc", r"D:\General Claude", r"D:\nothing"]);
        assert_eq!(top(&c, "gc", r"C:\"), vec![r"D:\General Claude", r"D:\gxxc"]);
    }

    #[test]
    fn visited_folders_rise_to_the_top() {
        let mut c = cands(&[r"D:\old\projects", r"D:\work\projects"]);
        c[1].frecency = 20.0;
        assert_eq!(top(&c, "projects", r"C:\")[0], r"D:\work\projects");
    }

    #[test]
    fn folders_next_to_you_win_ties() {
        let c = cands(&[r"D:\x\src", r"D:\y\src"]);
        assert_eq!(top(&c, "src", r"D:\y")[0], r"D:\y\src");
    }

    #[test]
    fn shallow_beats_deep_and_system_folders_sink() {
        let c = cands(&[
            r"C:\Program Files\Thing\docs",
            r"D:\a\b\c\d\e\docs",
            r"D:\docs",
        ]);
        assert_eq!(
            top(&c, "docs", r"C:\"),
            vec![r"D:\docs", r"D:\a\b\c\d\e\docs", r"C:\Program Files\Thing\docs"]
        );
    }

    #[test]
    fn current_folder_is_not_suggested() {
        let c = cands(&[r"D:\proj"]);
        assert!(top(&c, "proj", r"D:\proj").is_empty());
    }

    #[test]
    fn empty_query_shows_recent_and_nearby() {
        let mut c = cands(&[r"D:\here\child", r"D:\elsewhere", r"D:\fav"]);
        c[2].frecency = 5.0;
        assert_eq!(top(&c, "", r"D:\here"), vec![r"D:\fav", r"D:\here\child"]);
    }
}
