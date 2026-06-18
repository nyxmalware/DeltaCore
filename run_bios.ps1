# DeltaSystem BIOS Launch Script (Release)
$ErrorActionPreference = "Stop"

$ROOT = Split-Path -Parent $MyInvocation.MyCommand.Definition
$IMG = Join-Path $ROOT "solaros64.img"

if (-not (Test-Path $IMG)) {
    Write-Error "Error: solaros64.img not found!"
    exit 1
}

Write-Host "Launching QEMU in BIOS mode..." -ForegroundColor Green
& "C:\Program Files\qemu\qemu-system-x86_64.exe" -drive "file=$IMG,format=raw" -m 128M -cpu qemu64 -serial stdio
