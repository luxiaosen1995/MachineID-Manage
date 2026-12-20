[CmdletBinding()]
param(
    [string]$Version = "",
    [string]$RepoRoot = (Resolve-Path (Join-Path $PSScriptRoot "..")).Path
)

$ErrorActionPreference = "Stop"

if ([string]::IsNullOrWhiteSpace($Version)) {
    $package = Get-Content -LiteralPath (Join-Path $RepoRoot "package.json") -Raw | ConvertFrom-Json
    $Version = [string]$package.version
}
if ($Version -notmatch '^[0-9]+\.[0-9]+\.[0-9]+([-+][0-9A-Za-z.-]+)?$') {
    throw "Invalid version: $Version"
}

$candidates = @(
    (Join-Path $RepoRoot "target\release\machineid-manage.exe"),
    (Join-Path $RepoRoot "src-tauri\target\release\machineid-manage.exe")
)
$exe = $candidates | Where-Object { Test-Path -LiteralPath $_ -PathType Leaf } | Select-Object -First 1
if (-not $exe) {
    throw "Release executable not found. Run 'npm run tauri:build' first."
}

$name = "MachineID-Manage_${Version}_windows_portable"
$portableDir = Join-Path $RepoRoot $name
$zipPath = Join-Path $RepoRoot "${name}.zip"

if (Test-Path -LiteralPath $portableDir) {
    $resolvedDir = (Resolve-Path -LiteralPath $portableDir).Path
    if (-not $resolvedDir.StartsWith($RepoRoot, [System.StringComparison]::OrdinalIgnoreCase)) {
        throw "Refusing to remove a directory outside the repository: $resolvedDir"
    }
    Remove-Item -LiteralPath $resolvedDir -Recurse -Force
}
if (Test-Path -LiteralPath $zipPath) {
    Remove-Item -LiteralPath $zipPath -Force
}

New-Item -ItemType Directory -Force -Path $portableDir | Out-Null
New-Item -ItemType Directory -Force -Path (Join-Path $portableDir ".data") | Out-Null
Copy-Item -LiteralPath $exe -Destination (Join-Path $portableDir "machineid-manage.exe")
# Portable mode is opt-in: without this marker the app uses %LOCALAPPDATA%.
New-Item -ItemType File -Force -Path (Join-Path $portableDir "portable.mode") | Out-Null

Add-Type -AssemblyName System.IO.Compression.FileSystem
[System.IO.Compression.ZipFile]::CreateFromDirectory($portableDir, $zipPath, [System.IO.Compression.CompressionLevel]::Optimal, $true)

Write-Host "Portable package: $zipPath"
Write-Host "Layout: machineid-manage.exe, portable.mode, .data/ (data stays beside the executable in portable mode)"
