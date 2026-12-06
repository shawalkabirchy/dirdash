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

Write-Host "3/4 Hooking into your PowerShell profile ($PROFILE)..." -ForegroundColor Cyan
if (-not (Test-Path -LiteralPath $PROFILE)) { New-Item -ItemType File -Force $PROFILE | Out-Null }
if (-not (Select-String -LiteralPath $PROFILE -SimpleMatch "dirdash.exe' init powershell" -Quiet)) {
    # Guarded, because the profile may sync (OneDrive) to PCs where dirdash isn't installed.
    $q = $exe.Replace("'", "''")
    $line = "if (Test-Path -LiteralPath '$q') { Invoke-Expression (& '$q' init powershell | Out-String) }"
    Add-Content -LiteralPath $PROFILE -Encoding UTF8 -Value "`r`n$profileComment`r`n$line"
}
$policy = Get-ExecutionPolicy
if ($policy -in 'Restricted', 'AllSigned', 'Undefined') {
    Write-Warning "PowerShell won't run your profile under execution policy '$policy'. Fix it with:  Set-ExecutionPolicy -Scope CurrentUser RemoteSigned"
}

Write-Host '4/4 Scanning your drives (first time can take ~20s, after that under a second)...' -ForegroundColor Cyan
& $exe index

Write-Host ''
Write-Host 'Done! Open a NEW terminal window, then try:' -ForegroundColor Green
Write-Host '   j proj            jump to a folder whose name contains "proj"'
Write-Host '   cd proj  + Tab    same list, straight from cd'
Write-Host '   j                 the folders you visit most'
Write-Host 'In cmd.exe, "j proj" works too.'
