# Install the native GPUI build for the current Windows user.
[CmdletBinding()]
param(
    [Parameter(Mandatory)]
    [string]$FfmpegPath,

    [string]$ExecutablePath = (Join-Path $PSScriptRoot '..\target\release\gifnotjif.exe')
)

$ErrorActionPreference = 'Stop'
if ($env:OS -ne 'Windows_NT') { throw 'This installer requires Windows.' }

$sourceExe = (Get-Item -LiteralPath $ExecutablePath).FullName
$sourceFfmpeg = (Get-Item -LiteralPath $FfmpegPath).FullName
$sourceClipboard = (Get-Item -LiteralPath (Join-Path $PSScriptRoot '..\src\main\scripts\copy-gif.ps1')).FullName
$license = Join-Path $PSScriptRoot '..\LICENSE'
$interLicense = Join-Path $PSScriptRoot '..\assets\inter\OFL.txt'
$programs = Join-Path $env:LOCALAPPDATA 'Programs'
$destination = Join-Path $programs 'gifnotjif-gpui'
$targetExe = Join-Path $destination 'gifnotjif.exe'
if (Get-Process -Name gifnotjif -ErrorAction SilentlyContinue | Where-Object Path -eq $targetExe) {
    throw 'Quit the installed GPUI tray app before replacing it.'
}

$suffix = [guid]::NewGuid().ToString('N')
$stage = Join-Path $programs "gifnotjif-gpui-stage-$suffix"
$backup = Join-Path $programs "gifnotjif-gpui-backup-$suffix"
$shortcut = Join-Path ([Environment]::GetFolderPath('Programs')) 'gifnotjif (GPUI).lnk'
$stagedShortcut = Join-Path (Split-Path -Parent $shortcut) "gifnotjif-gpui-$suffix.lnk"
New-Item -ItemType Directory -Force -Path $stage | Out-Null
try {
    Copy-Item -LiteralPath $sourceExe -Destination (Join-Path $stage 'gifnotjif.exe')
    Copy-Item -LiteralPath $sourceFfmpeg -Destination (Join-Path $stage 'ffmpeg.exe')
    Copy-Item -LiteralPath $sourceClipboard -Destination (Join-Path $stage 'copy-gif.ps1')
    Copy-Item -LiteralPath $license -Destination (Join-Path $stage 'LICENSE')
    Copy-Item -LiteralPath $interLicense -Destination (Join-Path $stage 'Inter-OFL.txt')
    $shell = New-Object -ComObject WScript.Shell
    $link = $shell.CreateShortcut($stagedShortcut)
    $link.TargetPath = $targetExe
    $link.WorkingDirectory = $destination
    $link.Description = 'gifnotjif native screen recorder'
    $link.Save()

    if (Test-Path -LiteralPath $destination) {
        Move-Item -LiteralPath $destination -Destination $backup
    }
    $swapped = $false
    try {
        Move-Item -LiteralPath $stage -Destination $destination
        $swapped = $true
        if (Test-Path -LiteralPath $shortcut) {
            [IO.File]::Replace($stagedShortcut, $shortcut, [NullString]::Value)
        } else {
            [IO.File]::Move($stagedShortcut, $shortcut)
        }
    } catch {
        if ($swapped) { Move-Item -LiteralPath $destination -Destination $stage }
        if (Test-Path -LiteralPath $backup) {
            Move-Item -LiteralPath $backup -Destination $destination
        }
        throw
    }
} finally {
    if (Test-Path -LiteralPath $stage) { Remove-Item -LiteralPath $stage -Recurse }
    if (Test-Path -LiteralPath $stagedShortcut) { Remove-Item -LiteralPath $stagedShortcut }
}

if (Test-Path -LiteralPath $backup) { Remove-Item -LiteralPath $backup -Recurse }
Write-Output "Installed: $targetExe"
Write-Output "Start menu: $shortcut"
