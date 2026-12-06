//! dirdash: jump to any folder on your disk with ranked suggestions.

mod console;
mod history;
mod index;
mod picker;
mod rank;
mod shell;

use std::collections::HashMap;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode, Stdio};
use std::time::Instant;
use std::{env, fs};

use history::History;
use rank::{rank, Candidate, Context, Query};

const USAGE: &str = "\
dirdash: jump to any folder on your disk with ranked suggestions

Everyday use (after setup):
  j <words>          pick from matching folders and jump there
  j                  pick from the folders you visit most
  cd <word> + Tab    same picker, right from cd (PowerShell)

Commands:
  dirdash index [ROOT...]           scan drives for folders (default: all fixed drives)
  dirdash query [--explain] [-n N] <words>
                                print the ranked matches (--explain shows why)
  dirdash pick [--out FILE] <words> open the interactive picker
  dirdash add <path>                record a visit (the shell does this for you)
  dirdash init powershell | cmd     print the shell integration script

Data lives in %LOCALAPPDATA%\\dirdash (override with DIRDASH_DATA_DIR).
";

fn main() -> ExitCode {
    let args: Vec<String> = env::args_os().skip(1).map(|a| a.to_string_lossy().into_owned()).collect();
    let rest = args.get(1..).unwrap_or(&[]);
    let result = match args.first().map(String::as_str) {
        Some("index") => cmd_index(rest),
        Some("add") => cmd_add(rest),
        Some("query") => cmd_query(rest),
        Some("pick") => cmd_pick(rest),
        Some("init") => cmd_init(rest),
        None | Some("help" | "--help" | "-h") => {
            print!("{USAGE}");
            Ok(ExitCode::SUCCESS)
        }
        Some(other) => Err(format!("unknown command '{other}'. Run 'dirdash help'.")),
    };
    result.unwrap_or_else(|msg| {
        eprintln!("dirdash: {msg}");
        ExitCode::from(2)
    })
}

fn data_dir() -> Result<PathBuf, String> {
    let dir = env::var_os("DIRDASH_DATA_DIR")
        .map(PathBuf::from)
        .or_else(|| env::var_os("LOCALAPPDATA").map(|d| PathBuf::from(d).join("dirdash")))
        .ok_or("cannot find %LOCALAPPDATA%")?;
    fs::create_dir_all(&dir).map_err(|e| format!("cannot create {}: {e}", dir.display()))?;
    Ok(dir)
}

/// Splits arguments into flags we know and the words of the query (everything after `--` is a word).
fn split_args<'a>(args: &'a [String], flags_with_value: &[&str]) -> (HashMap<&'a str, Option<&'a str>>, Vec<&'a str>) {
    let (mut flags, mut words) = (HashMap::new(), Vec::new());
    let mut it = args.iter().map(String::as_str);
    while let Some(a) = it.next() {
        if a == "--" {
            words.extend(it.by_ref());
        } else if flags_with_value.contains(&a) {
            flags.insert(a, it.next());
        } else if a.starts_with("--") || (a.starts_with('-') && a.len() == 2) {
            flags.insert(a, None);
        } else {
            words.push(a);
        }
    }
    (flags, words)
}

fn cmd_index(args: &[String]) -> Result<ExitCode, String> {
    let (flags, words) = split_args(args, &[]);
    let quiet = flags.contains_key("--quiet");
    let roots: Vec<PathBuf> = if words.is_empty() { index::fixed_drives() } else { words.iter().map(PathBuf::from).collect() };
    let dir = data_dir()?;
    let lock = dir.join("index.lock");
    let _ = fs::write(&lock, std::process::id().to_string());
    if !quiet {
        let names: Vec<String> = roots.iter().map(|r| r.display().to_string()).collect();
        eprintln!("dirdash: scanning folders on {} ...", names.join(", "));
    }
    let started = Instant::now();
    let paths = index::build(&roots);
    let file = dir.join("index.txt");
    let saved = index::save(&file, &paths);
    let _ = fs::remove_file(&lock);
    saved.map_err(|e| format!("cannot write {}: {e}", file.display()))?;
    if !quiet {
        println!("Indexed {} folders in {:.1}s ({})", paths.len(), started.elapsed().as_secs_f64(), file.display());
    }
    Ok(ExitCode::SUCCESS)
}

fn cmd_add(args: &[String]) -> Result<ExitCode, String> {
    let (_, words) = split_args(args, &[]);
    if words.is_empty() {
        return Err("usage: dirdash add <path>".into());
    }
    let mut path = PathBuf::from(words.join(" "));
    if path.is_relative() {
        path = env::current_dir().map_err(|e| e.to_string())?.join(path);
    }
    let dir = data_dir()?;
    let mut history = History::load(&dir.join("history.tsv"));
    history.add(&path.to_string_lossy(), history::now());
    // Recording visits must never disturb the prompt, so a failed save stays silent.
    let _ = history.save();
    Ok(ExitCode::SUCCESS)
}

fn cmd_query(args: &[String]) -> Result<ExitCode, String> {
    let (flags, words) = split_args(args, &["-n"]);
    let limit = flags.get("-n").copied().flatten().and_then(|n| n.parse().ok()).unwrap_or(10);
    let explain = flags.contains_key("--explain");
    let dir = data_dir()?;
    let loaded = Instant::now();
    let (cands, ctx) = load_candidates(&dir)?;
    let load_ms = loaded.elapsed().as_millis();
    let ranked = Instant::now();
    let (hits, total) = rank(&cands, &Query::parse(&words.join(" ")), &ctx, limit);
    let rank_ms = ranked.elapsed().as_millis();

    let mut out = std::io::stdout().lock();
    for h in &hits {
        let c = &cands[h.idx];
        if !explain {
            let _ = writeln!(out, "{}", c.path);
            continue;
        }
        let mut why = vec![format!("{} {}", h.kind.label(), h.base)];
        for (value, label) in [
            (h.extra_words, "other words"),
            (h.visit_bonus, "visited"),
            (h.place_bonus, "nearby"),
            (-h.depth_penalty, "deep"),
            (-h.noise_penalty, "system/hidden"),
        ] {
            if value != 0 {
                why.push(format!("{value:+} {label}"));
            }
        }
        let _ = writeln!(out, "{:>5}  {}\n       = {}", h.total, c.path, why.join("  "));
    }
    if explain {
        let _ = writeln!(
            out,
            "\n{total} of {} folders matched. Loaded in {load_ms} ms, ranked in {rank_ms} ms.",
            cands.len()
        );
    }
    Ok(ExitCode::SUCCESS)
}

fn cmd_pick(args: &[String]) -> Result<ExitCode, String> {
    let (flags, words) = split_args(args, &["--out"]);
    let dir = data_dir()?;
    let (cands, ctx) = load_candidates(&dir)?;
    let choice = picker::run(&cands, &ctx, &words.join(" "))
        .map_err(|e| format!("the picker needs an interactive console window ({e})"))?;
    let Some(path) = choice else {
        return Ok(ExitCode::from(1));
    };
    if !Path::new(&path).is_dir() {
        return Err(format!("{path} no longer exists. Refresh the index with: dirdash index"));
    }
    match flags.get("--out").copied().flatten() {
        Some(file) => fs::write(file, &path).map_err(|e| format!("cannot write {file}: {e}"))?,
        None => println!("{path}"),
    }
    Ok(ExitCode::SUCCESS)
}

fn cmd_init(args: &[String]) -> Result<ExitCode, String> {
    let exe = env::current_exe().map_err(|e| e.to_string())?;
    match args.first().map(|s| s.to_lowercase()).as_deref() {
        Some("powershell" | "pwsh") => print!("{}", shell::powershell(&exe.to_string_lossy())),
        Some("cmd") => print!("{}", shell::cmd()),
        _ => return Err("usage: dirdash init powershell | cmd".into()),
    }
    Ok(ExitCode::SUCCESS)
}

/// Everything that can be suggested: the index, plus visited folders and
/// the folders right here (in case they are newer than the index).
fn load_candidates(dir: &Path) -> Result<(Vec<Candidate>, Context), String> {
    let index_file = dir.join("index.txt");
    let paths = match index::load(&index_file) {
        Ok(paths) => {
            refresh_if_stale(dir, &index_file);
            paths
        }
        Err(_) => {
            eprintln!("dirdash: building the folder index for the first time (only once, takes a few seconds)...");
            let paths = index::build(&index::fixed_drives());
            index::save(&index_file, &paths).map_err(|e| format!("cannot write {}: {e}", index_file.display()))?;
            paths
        }
    };
    let cwd = env::current_dir().map(|p| p.to_string_lossy().into_owned()).unwrap_or_default();
    let home = env::var("USERPROFILE").unwrap_or_default();
    let history = History::load(&dir.join("history.tsv"));
    let now = history::now();

    struct Extra {
        path: String,
        visits: f64,
        frecency: f64,
        from_history: bool,
        seen: bool,
    }
    let mut extras: HashMap<String, Extra> = HashMap::new();
    for v in &history.visits {
        let extra = Extra { path: v.path.clone(), visits: v.score, frecency: v.frecency(now), from_history: true, seen: false };
        extras.insert(v.path.to_lowercase(), extra);
    }
    for entry in fs::read_dir(&cwd).into_iter().flatten().flatten() {
        if entry.file_type().is_ok_and(|t| t.is_dir()) {
            if let Some(p) = entry.path().to_str() {
                let extra = Extra { path: p.to_string(), visits: 0.0, frecency: 0.0, from_history: false, seen: false };
                extras.entry(p.to_lowercase()).or_insert(extra);
            }
        }
    }

    let mut cands = Vec::with_capacity(paths.len() + extras.len());
    for p in paths {
        let Some(mut c) = Candidate::new(p, 0.0, 0.0) else { continue };
        if let Some(x) = extras.get_mut(c.lower()) {
            x.seen = true;
            c.visits = x.visits;
            c.frecency = x.frecency;
        }
        cands.push(c);
    }
    for x in extras.into_values().filter(|x| !x.seen) {
        if x.from_history && !Path::new(&x.path).is_dir() {
            continue; // visited once, deleted since
        }
        cands.extend(Candidate::new(x.path, x.visits, x.frecency));
    }
    Ok((cands, Context::new(&cwd, &home)))
}

/// Once the index is a day old, rebuild it in a hidden background process.
fn refresh_if_stale(dir: &Path, index_file: &Path) {
    use std::os::windows::process::CommandExt;
    const DETACHED_PROCESS: u32 = 0x0000_0008;
    const CREATE_NEW_PROCESS_GROUP: u32 = 0x0000_0200;
    let age = |p: &Path| fs::metadata(p).and_then(|m| m.modified()).ok().and_then(|t| t.elapsed().ok());
    if age(index_file).is_none_or(|a| a.as_secs() < 24 * 3600) {
        return;
    }
    let lock = dir.join("index.lock");
    if age(&lock).is_some_and(|a| a.as_secs() < 30 * 60) {
        return; // a refresh is already running
    }
    let Ok(exe) = env::current_exe() else { return };
    let _ = fs::write(&lock, "");
    let _ = Command::new(exe)
        .args(["index", "--quiet"])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .creation_flags(DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP)
        .spawn();
}
