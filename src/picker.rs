//! The interactive list: type to filter, arrows or Tab to move, Enter to jump.
//!
//! It opens right below the cursor when there is room. When the cursor is
//! near the bottom of the window it uses a temporary full screen instead, so
//! it never scrolls the shell's text, which would confuse PowerShell's line editor.

use std::io;

use unicode_width::{UnicodeWidthChar, UnicodeWidthStr};

use crate::console::{Console, Key};
use crate::rank::{rank, Candidate, Context, Query, Scored};

const MAX_RESULTS: usize = 200;
const PROMPT: &str = "dirdash>";
const INLINE_MAX_ROWS: i32 = 12;
const INLINE_MIN_ROWS: i32 = 7;

struct Ui<'a> {
    cands: &'a [Candidate],
    ctx: &'a Context,
    query: String,
    hits: Vec<Scored>,
    total: usize,
    sel: usize,
    scroll: usize,
}

impl Ui<'_> {
    fn refresh(&mut self) {
        let (hits, total) = rank(self.cands, &Query::parse(&self.query), self.ctx, MAX_RESULTS);
        self.hits = hits;
        self.total = total;
        self.sel = 0;
        self.scroll = 0;
    }

    fn move_by(&mut self, delta: isize, rows: usize) {
        let n = self.hits.len() as isize;
        if n == 0 {
            return;
        }
        let next = self.sel as isize + delta;
        // Single steps wrap around (like Tab in PowerShell); page jumps stop at the ends.
        self.sel = if delta.abs() == 1 { next.rem_euclid(n) } else { next.clamp(0, n - 1) } as usize;
        if self.sel < self.scroll {
            self.scroll = self.sel;
        } else if self.sel >= self.scroll + rows {
            self.scroll = self.sel + 1 - rows;
        }
    }
}

/// Shows the picker and returns the chosen folder, or `None` if cancelled.
pub fn run(cands: &[Candidate], ctx: &Context, initial: &str) -> io::Result<Option<String>> {
    let mut con = Console::open()?;
    let info = con.info()?;
    let start = if info.cursor_x == 0 { info.cursor_row } else { info.cursor_row + 1 };
    let room = info.height - start;
    let (fullscreen, top, height) = if room >= INLINE_MIN_ROWS {
        (false, start, room.min(INLINE_MAX_ROWS))
    } else {
        (true, 0, info.height.clamp(3, 30))
    };

    let mut ui = Ui { cands, ctx, query: initial.trim().to_string(), hits: Vec::new(), total: 0, sel: 0, scroll: 0 };
    ui.refresh();

    con.write(if fullscreen { "\x1b[?1049h\x1b[?25l" } else { "\x1b[?25l" })?;
    let result = event_loop(&mut con, &mut ui, top, height, info.width);

    // Put the screen back exactly as it was.
    let mut restore = String::new();
    if fullscreen {
        restore.push_str("\x1b[?1049l");
    } else {
        for r in 0..height {
            restore.push_str(&format!("\x1b[{};1H\x1b[2K", top + r + 1));
        }
        restore.push_str(&format!("\x1b[{};{}H", info.cursor_row + 1, info.cursor_x + 1));
    }
    restore.push_str("\x1b[?25h");
    con.write(&restore)?;
    result
}

fn event_loop(con: &mut Console, ui: &mut Ui, top: i32, height: i32, mut width: i32) -> io::Result<Option<String>> {
    let rows = (height - 2).max(1) as usize;
    loop {
        con.write(&frame(ui, top, height, width))?;
        let mut dirty = false;
        for key in con.read_keys()? {
            // Re-rank before any key that looks at the results (keeps pasting fast).
            if dirty && !matches!(key, Key::Char(_) | Key::Backspace | Key::DeleteWord | Key::ClearLine) {
                ui.refresh();
                dirty = false;
            }
            match key {
                Key::Char(c) => {
                    ui.query.push(c);
                    dirty = true;
                }
                Key::Backspace => dirty |= ui.query.pop().is_some(),
                Key::DeleteWord => {
                    let kept = ui.query.trim_end().rfind(' ').map_or(0, |i| i + 1);
                    ui.query.truncate(kept);
                    dirty = true;
                }
                Key::ClearLine => {
                    ui.query.clear();
                    dirty = true;
                }
                Key::Up => ui.move_by(-1, rows),
                Key::Down => ui.move_by(1, rows),
                Key::PageUp => ui.move_by(-(rows as isize), rows),
                Key::PageDown => ui.move_by(rows as isize, rows),
                Key::Enter => {
                    if let Some(hit) = ui.hits.get(ui.sel) {
                        return Ok(Some(ui.cands[hit.idx].path.clone()));
                    }
                }
                Key::Cancel => return Ok(None),
                Key::Resize => width = con.info()?.width,
            }
        }
        if dirty {
            ui.refresh();
        }
    }
}

/// Draws the whole picker as one string of text and escape codes.
fn frame(ui: &Ui, top: i32, height: i32, width: i32) -> String {
    let w = (width - 1).max(20) as usize; // never touch the last column: it would wrap
    let rows = (height - 2).max(1) as usize;
    let mut s = String::new();
    let goto = |s: &mut String, row: usize| s.push_str(&format!("\x1b[{};1H\x1b[2K", top as usize + row + 1));

    goto(&mut s, 0);
    s.push_str(&format!("\x1b[1;36m{PROMPT}\x1b[0m "));
    // The prompt, a space, the query and the 1-column cursor block must fit in `w`.
    s.push_str(&tail(&ui.query, w.saturating_sub(PROMPT.len() + 2)));
    s.push_str("\x1b[7m \x1b[0m");

    for r in 0..rows {
        goto(&mut s, r + 1);
        if let Some(hit) = ui.hits.get(ui.scroll + r) {
            row(&mut s, &ui.cands[hit.idx], ui.scroll + r == ui.sel, w);
        } else if r == 0 && ui.hits.is_empty() {
            let msg = if ui.query.trim().is_empty() {
                "  Type part of a folder name. Your visited folders will show up here."
            } else {
                "  No folder name matches. Try fewer letters, or refresh with: dirdash index"
            };
            s.push_str(&format!("\x1b[90m{}\x1b[0m", head(msg, w)));
        }
    }

    goto(&mut s, rows + 1);
    let count = if ui.total > ui.hits.len() {
        format!("top {} of {}", ui.hits.len(), ui.total)
    } else {
        format!("{} found", ui.total)
    };
    let help = format!("  {count}  ·  ↑↓/Tab move  ·  Enter jump  ·  Esc cancel  ·  * = visited before");
    s.push_str(&format!("\x1b[90m{}\x1b[0m", head(&help, w)));
    s
}

fn row(s: &mut String, c: &Candidate, selected: bool, w: usize) {
    let split = c.path.rfind('\\').map_or(0, |i| i + 1);
    let (parent, name) = fit(&c.path[..split], &c.path[split..], w.saturating_sub(3));
    let star = if c.visits > 0.0 { "\x1b[33m*" } else { " " };
    if selected {
        s.push_str(&format!("\x1b[1;36m>{star}\x1b[0m \x1b[36m{parent}\x1b[1;36m{name}\x1b[0m"));
    } else {
        s.push_str(&format!(" {star}\x1b[0m \x1b[90m{parent}\x1b[0;1m{name}\x1b[0m"));
    }
}

/// Fits `parent\name` into `max` columns, cutting the parent's start first
/// (the folder name is the part you care about).
fn fit(parent: &str, name: &str, max: usize) -> (String, String) {
    if parent.width() + name.width() <= max {
        return (parent.to_string(), name.to_string());
    }
    if name.width() + 2 > max {
        return (String::new(), head(name, max));
    }
    (format!("…{}", tail(parent, max - name.width() - 1)), name.to_string())
}

/// The start of `text`, at most `max` columns wide.
fn head(text: &str, max: usize) -> String {
    if text.width() <= max {
        return text.to_string();
    }
    let mut out = String::new();
    let mut used = 0;
    for ch in text.chars() {
        let cw = ch.width().unwrap_or(0);
        if used + cw + 1 > max {
            break;
        }
        used += cw;
        out.push(ch);
    }
    out.push('…');
    out
}

/// The end of `text`, at most `max` columns wide.
fn tail(text: &str, max: usize) -> String {
    let mut used = 0;
    let mut chars: Vec<char> = Vec::new();
    for ch in text.chars().rev() {
        let cw = ch.width().unwrap_or(0);
        if used + cw > max {
            break;
        }
        used += cw;
        chars.push(ch);
    }
    chars.iter().rev().collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn long_paths_keep_the_folder_name() {
        let (p, n) = fit(r"C:\Users\someone\very\deep\folder\", "Projects", 20);
        assert_eq!(n, "Projects");
        assert!(p.starts_with('…') && p.ends_with("folder\\"));
        assert!(p.width() + n.width() <= 20);
    }

    /// What the terminal shows for one drawn row: text without the escape codes.
    fn visible(s: &str) -> String {
        let mut out = String::new();
        let mut chars = s.chars();
        while let Some(c) = chars.next() {
            if c == '\x1b' {
                chars.by_ref().find(|c| c.is_ascii_alphabetic());
            } else {
                out.push(c);
            }
        }
        out
    }

    #[test]
    fn a_long_query_never_wraps_the_line() {
        let ctx = Context::new(r"C:\", r"C:\Users\me");
        for width in [30, 80] {
            let ui = Ui { cands: &[], ctx: &ctx, query: "x".repeat(200), hits: Vec::new(), total: 0, sel: 0, scroll: 0 };
            let drawn = frame(&ui, 0, 5, width);
            let first = drawn.split("\x1b[2;1H").next().unwrap();
            assert!(visible(first).width() < width as usize, "query line overflows at width {width}");
        }
    }

    #[test]
    fn short_paths_are_untouched() {
        assert_eq!(fit(r"D:\", "Work", 40), (r"D:\".to_string(), "Work".to_string()));
    }
}
