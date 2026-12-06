<#
  Removes everything install.ps1 set up: the PATH entry, the profile line,
  and %LOCALAPPDATA%\dirdash (program, folder index and visit history).
#>
$ErrorActionPreference = 'Stop'
$dir = Join-Path $env:LOCALAPPDATA 'dirdash'
$bin = Join-Path $dir 'bin'

$envKey = [Microsoft.Win32.Registry]::CurrentUser.OpenSubKey('Environment', $true)
$path = [string]$envKey.GetValue('Path', '', [Microsoft.Win32.RegistryValueOptions]::DoNotExpandEnvironmentNames)
$parts = $path -split ';'
if ($parts -contains $bin) {
    $envKey.SetValue('Path', (($parts | Where-Object { $_ -and $_ -ne $bin }) -join ';'), $envKey.GetValueKind('Path'))
    Write-Host "Removed $bin from your PATH."
}
$envKey.Close()

# Windows PowerShell 5.1 and PowerShell 7 profiles.
$docs = [Environment]::GetFolderPath('MyDocuments')
foreach ($p in (Join-Path $docs 'WindowsPowerShell\Microsoft.PowerShell_profile.ps1'),
               (Join-Path $docs 'PowerShell\Microsoft.PowerShell_profile.ps1')) {
    if (-not (Test-Path -LiteralPath $p)) { continue }
    $lines = @(Get-Content -LiteralPath $p)
    $kept = @($lines | Where-Object { $_ -notmatch "dirdash\.exe' init powershell" -and $_ -notlike '# dirdash: smart folder jumping*' })
    if ($kept.Count -ne $lines.Count) {
        Set-Content -LiteralPath $p -Encoding UTF8 -Value $kept
        Write-Host "Removed the dirdash line from $p."
    }
}

if (Test-Path -LiteralPath $dir) {
    Remove-Item -LiteralPath $dir -Recurse -Force
    Write-Host "Deleted $dir."
}
Write-Host 'dirdash is uninstalled. Open a new terminal to finish.' -ForegroundColor Green
