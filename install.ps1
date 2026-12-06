<#
  Installs dirdash for your user account (no admin needed):
    1. uses the dirdash.exe next to this script (release zip), or builds it (needs Rust: https://rustup.rs)
    2. copies dirdash.exe and j.cmd to %LOCALAPPDATA%\dirdash\bin and adds that folder to your PATH
    3. adds one line to your PowerShell profile so `j` and `cd <word> + Tab` work
    4. scans your drives once
  Undo all of it with uninstall.ps1.
#>
$ErrorActionPreference = 'Stop'
$bin = Join-Path $env:LOCALAPPDATA 'dirdash\bin'
$exe = Join-Path $bin 'dirdash.exe'
$profileComment = '# dirdash: smart folder jumping (remove with uninstall.ps1)'

function Send-EnvironmentChanged {
    # Lets Explorer and newly opened terminals see the new PATH without signing out.
    if (-not ('Dirdash.Native' -as [type])) {
        Add-Type -Namespace Dirdash -Name Native -MemberDefinition @'
[DllImport("user32.dll", CharSet = CharSet.Unicode)]
public static extern IntPtr SendMessageTimeout(IntPtr hWnd, uint Msg, UIntPtr wParam, string lParam, uint fuFlags, uint uTimeout, out UIntPtr lpdwResult);
'@
    }
    $result = [UIntPtr]::Zero
    [void][Dirdash.Native]::SendMessageTimeout([IntPtr]0xffff, 0x1A, [UIntPtr]::Zero, 'Environment', 2, 5000, [ref]$result)
}

# The release zip ships dirdash.exe next to this script; a source checkout builds it.
$built = Join-Path $PSScriptRoot 'dirdash.exe'
if (Test-Path -LiteralPath $built) {
    Write-Host '1/4 Using the included dirdash.exe' -ForegroundColor Cyan
} else {
    Write-Host '1/4 Building dirdash...' -ForegroundColor Cyan
    cargo build --release --manifest-path (Join-Path $PSScriptRoot 'Cargo.toml')
    if ($LASTEXITCODE -ne 0) { throw 'Build failed. Is Rust installed? See https://rustup.rs' }
    $built = Join-Path $PSScriptRoot 'target\release\dirdash.exe'
}

Write-Host "2/4 Copying to $bin and adding it to your PATH..." -ForegroundColor Cyan
New-Item -ItemType Directory -Force $bin | Out-Null
Copy-Item -LiteralPath $built $exe -Force
& $exe init cmd | Set-Content -Encoding Ascii (Join-Path $bin 'j.cmd')

# Edit the registry value directly so entries like %USERPROFILE%\... keep working.
$envKey = [Microsoft.Win32.Registry]::CurrentUser.OpenSubKey('Environment', $true)
$path = [string]$envKey.GetValue('Path', '', [Microsoft.Win32.RegistryValueOptions]::DoNotExpandEnvironmentNames)
if (($path -split ';') -notcontains $bin) {
    $kind = if ($path) { $envKey.GetValueKind('Path') } else { [Microsoft.Win32.RegistryValueKind]::ExpandString }
    $envKey.SetValue('Path', ((@($path.TrimEnd(';'), $bin) | Where-Object { $_ }) -join ';'), $kind)
    Send-EnvironmentChanged
}
$envKey.Close()
if (($env:Path -split ';') -notcontains $bin) { $env:Path = "$env:Path;$bin" }

Write-Host '3/4 Hooking into PowerShell...' -ForegroundColor Cyan
# Windows PowerShell 5.1 (built into Windows) and PowerShell 7 (pwsh) each have their own profile.
$docs = [Environment]::GetFolderPath('MyDocuments')
$hasPwsh7 = [bool](Get-Command pwsh -ErrorAction SilentlyContinue) -or (Test-Path -LiteralPath (Join-Path $docs 'PowerShell'))
$targets = @(@{ Name = 'Windows PowerShell 5.1'; Path = Join-Path $docs 'WindowsPowerShell\Microsoft.PowerShell_profile.ps1' })
if ($hasPwsh7) { $targets += @{ Name = 'PowerShell 7'; Path = Join-Path $docs 'PowerShell\Microsoft.PowerShell_profile.ps1' } }
# Guarded, because the profile may sync (OneDrive) to PCs where dirdash isn't installed.
$q = $exe.Replace("'", "''")
$line = "if (Test-Path -LiteralPath '$q') { Invoke-Expression (& '$q' init powershell | Out-String) }"
foreach ($t in $targets) {
    if (-not (Test-Path -LiteralPath $t.Path)) { New-Item -ItemType File -Force $t.Path | Out-Null }
    if (-not (Select-String -LiteralPath $t.Path -SimpleMatch "dirdash.exe' init powershell" -Quiet)) {
        Add-Content -LiteralPath $t.Path -Encoding UTF8 -Value "`r`n$profileComment`r`n$line"
    }
    Write-Host "    $($t.Name): $($t.Path)"
}
if (-not $hasPwsh7) { Write-Host '    (PowerShell 7 not found. If you install it later, run install.ps1 again.)' }
# Windows PowerShell 5.1 blocks all scripts by default, your profile included, so the dirdash line
# would never run there. (PowerShell 7 allows scripts made on this PC by default.)
function Invoke-WindowsPowerShell([string]$command) {
    # Runs in a fresh Windows PowerShell 5.1. This installer's own "-ExecutionPolicy Bypass" is passed
    # on to child processes in $env:PSExecutionPolicyPreference and would hide the real setting.
    $ErrorActionPreference = 'Continue'
    $saved = $env:PSExecutionPolicyPreference
    Remove-Item Env:PSExecutionPolicyPreference -ErrorAction SilentlyContinue
    try { & (Join-Path $env:SystemRoot 'System32\WindowsPowerShell\v1.0\powershell.exe') -NoProfile -Command $command }
    finally { if ($saved) { $env:PSExecutionPolicyPreference = $saved } }
}
$blocked = 'Restricted', 'AllSigned', 'Undefined'
$policy = Invoke-WindowsPowerShell 'Get-ExecutionPolicy'
if ($policy -in $blocked) {
    Write-Host "    Windows PowerShell is set to block scripts ('$policy'), including your profile, so dirdash would not load there." -ForegroundColor Yellow
    Write-Host '    The usual fix is RemoteSigned for your account only: scripts made on this PC run, downloaded ones still need a signature.' -ForegroundColor Yellow
    $answer = 'n'
    try { $answer = Read-Host '    Allow that now? [Y/n]' } catch { }   # no answer possible when run non-interactively
    if ($answer -notmatch '^\s*n') {
        Invoke-WindowsPowerShell 'Set-ExecutionPolicy -Scope CurrentUser RemoteSigned -Force'
        $policy = Invoke-WindowsPowerShell 'Get-ExecutionPolicy'
    }
    if ($policy -in $blocked) {
        Write-Warning "Windows PowerShell still blocks your profile ('$policy'), so dirdash won't load there (cmd.exe works). To fix it later:  Set-ExecutionPolicy -Scope CurrentUser RemoteSigned"
    } else {
        Write-Host "    Windows PowerShell now runs your profile ('$policy')."
    }
}

Write-Host '4/4 Scanning your drives (first time can take ~20s, after that under a second)...' -ForegroundColor Cyan
& $exe index

Write-Host ''
Write-Host 'Done! Open a NEW terminal window, then try:' -ForegroundColor Green
Write-Host '   j proj            jump to a folder whose name contains "proj"'
Write-Host '   cd proj  + Tab    same list, straight from cd'
Write-Host '   j                 the folders you visit most'
Write-Host 'In cmd.exe, "j proj" works too.'
