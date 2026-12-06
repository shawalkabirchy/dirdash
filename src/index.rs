//! Builds the list of every folder on your drives.
//!
//! Some folders are huge and never worth jumping into (node_modules, .git,
//! C:\Windows, AppData caches...). We still list the folder itself, but we
//! do not walk inside it. That keeps the index small and the walk fast.

use std::fs;
use std::io::{self, BufWriter, Write};
use std::path::{Path, PathBuf};

use jwalk::{Parallelism, WalkDir};

/// What to do with a folder found during the walk.
#[derive(PartialEq)]
enum Action {
    /// List it and walk inside it.
    Walk,
    /// List it, but do not walk inside it.
    ListOnly,
    /// Leave it out entirely.
    Skip,
}

fn classify(name: &str, at_drive_root: bool, path: &Path) -> Action {
    let name = name.to_lowercase();
    if name.starts_with('$')
        || matches!(name.as_str(), "system volume information" | "config.msi" | "msocache")
    {
        return Action::Skip;
    }
    if at_drive_root
        && matches!(name.as_str(), "windows" | "windows.old" | "programdata" | "perflogs" | "recovery")
    {
        return Action::ListOnly;
    }
    match name.as_str() {
        // Package managers, build output and tool caches.
        "node_modules" | "bower_components" | ".git" | ".svn" | ".hg" | "__pycache__" | ".venv"
        | "venv" | "site-packages" | ".tox" | ".mypy_cache" | ".pytest_cache" | ".ruff_cache"
        | ".gradle" | ".m2" | ".npm" | ".nuget" | ".cargo" | ".rustup" | ".cache" | ".vscode"
        | ".next" | ".nuxt" | ".angular" | ".turbo" | ".terraform" | ".expo" | ".dart_tool"
        | ".pub-cache" | "appdata" | "windowsapps" | "winsxs" => Action::ListOnly,
        // Rust's build folder marks itself with CACHEDIR.TAG; a folder you named "target" does not.
        "target" if path.join("CACHEDIR.TAG").exists() => Action::ListOnly,
        _ => Action::Walk,
    }
}

/// All fixed (non-removable, non-network) drives, like C:\ and D:\.
pub fn fixed_drives() -> Vec<PathBuf> {
    use windows_sys::Win32::Storage::FileSystem::{GetDriveTypeW, GetLogicalDrives};
    const DRIVE_FIXED: u32 = 3;
    let mask = unsafe { GetLogicalDrives() };
    (0..26u8)
        .filter(|i| mask & (1 << i) != 0)
        .map(|i| format!("{}:\\", (b'A' + i) as char))
        .filter(|root| {
            let wide: Vec<u16> = root.encode_utf16().chain(Some(0)).collect();
            unsafe { GetDriveTypeW(wide.as_ptr()) == DRIVE_FIXED }
        })
        .map(PathBuf::from)
        .collect()
}

/// Walks the given roots (all CPU cores in parallel) and returns every folder path.
pub fn build(roots: &[PathBuf]) -> Vec<String> {
    let mut out = Vec::new();
    for root in roots {
        let walker = WalkDir::new(root)
            .skip_hidden(false)
            .follow_links(false)
            .parallelism(Parallelism::RayonNewPool(0))
            .process_read_dir(|depth, dir, _state, children| {
                if depth.is_none() {
                    return; // jwalk's first call holds only the root itself
                }
                // Keep real folders only. Junctions and symlinks are dropped,
                // which also protects us from loops like "Application Data".
                children.retain(|r| r.as_ref().map(|e| e.file_type.is_dir()).unwrap_or(false));
                let at_drive_root = depth == Some(0) && dir.parent().is_none();
                children.retain_mut(|r| {
                    let Ok(entry) = r else { return false };
                    let name = entry.file_name.to_string_lossy();
                    match classify(&name, at_drive_root, &dir.join(&entry.file_name)) {
                        Action::Skip => false,
                        Action::ListOnly => {
                            entry.read_children_path = None;
                            true
                        }
                        Action::Walk => true,
                    }
                });
            });
        for entry in walker.into_iter().flatten() {
            if entry.depth == 0 {
                continue; // the root itself
            }
            if let Some(p) = entry.path().to_str() {
                out.push(p.to_string());
            }
        }
    }
    out
}

/// Writes the index to a temporary file, then swaps it in, so a reader
/// never sees a half-written index.
pub fn save(file: &Path, paths: &[String]) -> io::Result<()> {
    let tmp = file.with_extension("tmp");
    {
        let mut w = BufWriter::new(fs::File::create(&tmp)?);
        for p in paths {
            w.write_all(p.as_bytes())?;
            w.write_all(b"\n")?;
        }
        w.flush()?;
    }
    fs::rename(&tmp, file)
}

pub fn load(file: &Path) -> io::Result<Vec<String>> {
    let text = fs::read_to_string(file)?;
    Ok(text.lines().filter(|l| !l.is_empty()).map(String::from).collect())
}
