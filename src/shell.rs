//! Scripts that connect dirdash to your shell (`dirdash init powershell` / `dirdash init cmd`).

const POWERSHELL: &str = r#"# dirdash: PowerShell integration. Load it from your $PROFILE with:
#   Invoke-Expression (& '{EXE}' init powershell | Out-String)

$global:__dirdash_exe = '{EXE}'

# Opens the picker and returns the chosen folder (nothing if you pressed Esc).
# The answer comes back through a temp file so non-English folder names survive.
function global:__dirdash_pick([string]$Query) {
    $out = [System.IO.Path]::GetTempFileName()
    try {
        & $global:__dirdash_exe pick --out $out -- $Query
        if ($LASTEXITCODE -eq 0) {
            $dir = [System.IO.File]::ReadAllText($out, [System.Text.Encoding]::UTF8).Trim()
            if ($dir) { return $dir }
        }
    } finally {
        Remove-Item -LiteralPath $out -Force -ErrorAction SilentlyContinue
    }
}

# j <words>: jump to a folder. Just "j" lists the folders you visit most.
function global:j {
    $dir = __dirdash_pick ($args -join ' ')
    if ($dir) { Set-Location -LiteralPath $dir }
}

# Remember each folder you go to, so the ones you use rank higher.
$global:__dirdash_last_dir = $ExecutionContext.SessionState.Path.CurrentFileSystemLocation.ProviderPath
if (-not $global:__dirdash_prompt_hooked) {
    $global:__dirdash_prompt_hooked = $true
    $global:__dirdash_prompt = $function:prompt
    function global:prompt {
        $savedExit = $global:LASTEXITCODE
        $loc = $ExecutionContext.SessionState.Path.CurrentLocation
        if ($loc.Provider.Name -eq 'FileSystem' -and $loc.ProviderPath -ne $global:__dirdash_last_dir) {
            $global:__dirdash_last_dir = $loc.ProviderPath
            & $global:__dirdash_exe add -- $loc.ProviderPath
        }
        $global:LASTEXITCODE = $savedExit
        & $global:__dirdash_prompt
    }
}

# Tab after "cd <word>" opens the picker. Everything else gets normal Tab completion,
# including paths you are typing yourself, like "cd .\sr" or "cd D:\Ge".
if (Get-Module PSReadLine) {
    if (-not $global:__dirdash_tab_fallback) {
        $bound = Get-PSReadLineKeyHandler | Where-Object { $_.Key -eq 'Tab' } | Select-Object -First 1
        $global:__dirdash_tab_fallback = if ($bound -and $bound.Function -ne 'DirdashTab') { $bound.Function } else { 'TabCompleteNext' }
    }
    Set-PSReadLineKeyHandler -Key Tab -BriefDescription 'DirdashTab' -LongDescription 'dirdash: folder suggestions after cd, normal completion otherwise' -ScriptBlock {
        param($key, $arg)
        $line = $null
        $cursor = $null
        [Microsoft.PowerShell.PSConsoleReadLine]::GetBufferState([ref]$line, [ref]$cursor)
        if ($cursor -eq $line.Length -and $line -match '^\s*(?:cd|chdir|sl|set-location|j)\s+([^\s\-.~\\/''"$][^\\/:''"$]*?)\s*$') {
            $dir = __dirdash_pick $Matches[1]
            if ($dir) {
                $quoted = "'" + $dir.Replace("'", "''") + "'"
                $command = if ($dir -match '[\[\]]') { "cd -LiteralPath $quoted" } else { "cd $quoted" }
                [Microsoft.PowerShell.PSConsoleReadLine]::Replace(0, $line.Length, $command)
                [Microsoft.PowerShell.PSConsoleReadLine]::AcceptLine()
            }
            return
        }
        $fallback = $global:__dirdash_tab_fallback
        [Microsoft.PowerShell.PSConsoleReadLine]::$fallback($key, $arg)
    }
}
"#;

const CMD: &str = r#"@echo off
rem dirdash: jump to a folder from cmd.exe. Usage: j [words]
rem Keep this file next to dirdash.exe, in a folder that is on your PATH.
set "__dirdash_out=%TEMP%\dirdash-pick-%RANDOM%%RANDOM%.txt"
"%~dp0dirdash.exe" pick --out "%__dirdash_out%" -- %*
if errorlevel 1 goto __dirdash_done
for /f "tokens=2 delims=:." %%c in ('chcp') do set "__dirdash_cp=%%c"
chcp 65001 >nul
set "__dirdash_dir="
set /p __dirdash_dir=<"%__dirdash_out%"
chcp %__dirdash_cp% >nul
if defined __dirdash_dir (
    cd /d "%__dirdash_dir%"
    "%~dp0dirdash.exe" add -- "%__dirdash_dir%"
)
:__dirdash_done
del "%__dirdash_out%" 2>nul
set "__dirdash_out="
set "__dirdash_dir="
set "__dirdash_cp="
"#;

pub fn powershell(exe: &str) -> String {
    POWERSHELL.replace("{EXE}", &exe.replace('\'', "''"))
}

/// Batch files need Windows line endings, or `goto` can miss its label.
pub fn cmd() -> String {
    CMD.replace('\n', "\r\n")
}
