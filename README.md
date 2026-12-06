# dirdash

Jump to any folder on your disk from PowerShell (Windows PowerShell 5.1 and PowerShell 7) or CMD by typing a few letters.
No full paths, no switching drives first.

![dirdash demo: cd proj + Tab shows a ranked list of folders; j gs jumps to Game Studio; j inv jumps to Invoices](docs/demo.gif)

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

## dirdash or zoxide?

[zoxide](https://github.com/ajeetdsouza/zoxide) is the popular, mature tool for jumping between folders,
and dirdash borrows two of its ideas: your last word must match the folder's own name, and visits
are weighted by "frecency" with zoxide's formula. The main difference is where suggestions come from:
zoxide knows the folders you have visited, while dirdash also lists every folder on your drives.

| | dirdash | zoxide |
|---|---|---|
| Folders it can suggest | every folder on your fixed drives, visited or not | folders you have visited (or imported from z, autojump and others) |
| Order of matches | how well the name matches, plus your visits, where you are, and how deep it is | your visits (frecency) |
| `j foo` / `z foo` | shows a ranked list; Enter takes the top one | jumps straight to the best match |
| Picking from a list | built in, also from `cd foo` + Tab in PowerShell | `zi foo`, which needs [fzf](https://github.com/junegunn/fzf); `z foo` Space+Tab in bash, fish and zsh |
| CMD | built in | through [clink](https://github.com/chrisant996/clink) and the clink-zoxide plugin |
| Platforms and shells | Windows: PowerShell 5.1 and 7, CMD | Linux, macOS, Windows and more; bash, zsh, fish, PowerShell, Nushell and others |
| Disk scanning | keeps a list of every folder (about 3 MB for 34,000 folders) and refreshes it daily in the background | none: it stores only the folders you visit |
| Maturity | new (0.1.x), not code-signed | years of wide use; in winget, Scoop, Homebrew and most Linux distros |

**zoxide fits better** if you work across several operating systems or shells, or you like `z foo` jumping
instantly without a list.
**dirdash fits better** if you're on Windows and want to reach folders you haven't opened yet (a fresh clone,
another drive, a folder someone just told you about), want to see the choices before jumping, or use CMD.

## Install / uninstall

**From a release (no Rust needed):**

1. Download `dirdash-<version>-windows-x64.zip` from [Releases](https://github.com/shawalkabirchy/dirdash/releases).
2. Right-click it and choose **Extract All**.
3. In the extracted `dirdash-<version>-windows-x64` folder, double-click **`install.cmd`**.
   Windows will warn that the file "doesn't have a valid digital signature that verifies its publisher".
   That's expected: dirdash isn't code-signed, and Windows shows this for any unsigned download. Click **Run**.
   (If you see "Windows protected your PC" instead, click **More info → Run anyway**.)
4. Open a new terminal window.

To remove dirdash, double-click **`uninstall.cmd`** in the same folder (the same warning appears; click **Run**).
Keep the folder, or download the zip again later.

To skip the warning: before extracting, right-click the zip, choose **Properties**, tick **Unblock**, then click **OK**.

Prefer the terminal? In the extracted folder, run what those two files run:

```powershell
powershell -ExecutionPolicy Bypass -File .\install.ps1     # adds to PATH, hooks your PowerShell profiles (5.1, and 7 if installed), scans drives
powershell -ExecutionPolicy Bypass -File .\uninstall.ps1   # removes all of it
```

(`-ExecutionPolicy Bypass` applies to that one run of the installer, because Windows blocks scripts downloaded from the internet. It changes no settings.)

Windows PowerShell 5.1 blocks *all* scripts by default, including your profile, where dirdash loads.
If yours does, the installer explains and asks before switching your account to `RemoteSigned`
(scripts made on your PC run; downloaded ones still need a signature). Uninstalling leaves that setting as it is.

**From source:** clone the repo and run `install.cmd` (or `install.ps1`); it builds with Rust (`rustup`) first.

No admin rights needed. Then open a new terminal window.

> **Windows Defender warning?** dirdash.exe isn't code-signed, and Defender's machine-learning
> scan sometimes flags new unsigned programs (e.g. "Bearfoos.A!ml"). The full source is here;
> you can build it yourself, and please report false positives at
> https://www.microsoft.com/wdsi/filesubmission.

## How the ranking works

A drive has thousands of folders containing "proj", so ranking is what makes this usable.
See the top of `src/rank.rs` for the full rules; in short:

1. **The last word must match the folder's own name** (the same rule zoxide uses). `proj` finds `D:\Projects`,
   not the 5,000 folders inside it. This alone cuts thousands of matches down to a few hundred.
2. **Match quality** gives a base score: exact 100 › starts-with 85 › word-start 70 › contains 55 › fuzzy ≤45.
3. **Your habits** add up to +60: folders you visit often and recently ("frecency", with zoxide's weights).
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

## License

MIT. See [LICENSE](LICENSE).
