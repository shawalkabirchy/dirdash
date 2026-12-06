# dirdash

Jump to any folder on your disk from PowerShell or CMD by typing a few letters.
No full paths, no switching drives first.

```
PS C:\Users\you> cd proj        ← press Tab here
dirdash> proj
>  C:\Users\you\Projects
   D:\Work\Projects
   C:\Users\you\old-projects
   ...
  top 200 of 288  ·  ↑↓/Tab move  ·  Enter jump  ·  Esc cancel  ·  * = visited before
```

## Use

| You type | What happens |
|---|---|
| `j proj` | a ranked list of matching folders; Enter jumps there |
| `cd proj` then **Tab** | the same list, right from `cd` (PowerShell) |
| `j` | the folders you visit most |
| `j d:` | the top-level folders of drive D |
| `j work api` | `api` folders with `work` somewhere above them |
| `j gs` | fuzzy initials: finds `Game Studio` |
| `cd .\sr` + Tab | normal PowerShell completion (dirdash stays out of the way) |

In the list: type to narrow, **↑ ↓** or **Tab** to move, **Enter** to jump, **Esc** to cancel.

## Install / uninstall

```powershell
.\install.ps1      # builds, adds to PATH, hooks your PowerShell profile, scans drives
.\uninstall.ps1    # removes all of it
```

Needs Rust (`rustup`) to build. No admin rights needed.

## How the ranking works

A drive has thousands of folders containing "proj", so ranking is what makes this usable.
See the top of `src/rank.rs` for the full rules; in short:

1. **The last word must match the folder's own name.** `proj` finds `D:\Projects`,
   not the 5,000 folders inside it. This alone cuts thousands of matches down to a few hundred.
2. **Match quality** gives a base score: exact 100 › starts-with 85 › word-start 70 › contains 55 › fuzzy ≤45.
3. **Your habits** add up to +60: folders you visit often and recently ("frecency").
4. **Where you are** adds +25 for folders right inside the current one.
5. **Noise sinks**: deep folders, Program Files/AppData, and dot-folders lose points.

See why something ranked where it did:

```
> dirdash query --explain game
  112  D:\Unity Game
       = word-start 74  +38 visited
   88  D:\Games
       = starts-with 88
```

## Files

| Path | What |
|---|---|
| `src/rank.rs` | matching and scoring (with tests) |
| `src/index.rs` | scans drives, skipping node_modules, .git, C:\Windows, etc. |
| `src/history.rs` | visit history with aging |
| `src/picker.rs` | the interactive list |
| `src/console.rs` | raw Windows console input/output |
| `src/shell.rs` | PowerShell and CMD integration scripts |
| `dirdash.rc`, `dirdash.exe.manifest`, `build.rs` | Windows version info and manifest embedded in the exe (without them Defender's ML scan flagged the unsigned exe as a false positive) |
| `%LOCALAPPDATA%\dirdash\` | `index.txt` (folders), `history.tsv` (visits) |

The index refreshes itself in the background once it is a day old, or run `dirdash index` any time.
