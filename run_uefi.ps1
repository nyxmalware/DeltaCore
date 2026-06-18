# DeltaSystem UEFI Launch Script (Release)
$ErrorActionPreference = "Stop"

$ROOT = Split-Path -Parent $MyInvocation.MyCommand.Definition
$UEFI_ROOT = Join-Path $ROOT "uefi_root"
$EDK2 = "C:\Program Files\qemu\share\edk2-x86_64-code.fd"

if (-not (Test-Path $UEFI_ROOT)) {
    Write-Error "Error: uefi_root directory not found!"
    exit 1
}

if (-not (Test-Path $EDK2)) {
    Write-Warning "edk2-x86_64-code.fd not found in C:\Program Files\qemu\share\`nTrying to run without explicit pflash (QEMU might use default UEFI if configured)..."
    & "C:\Program Files\qemu\qemu-system-x86_64.exe" -drive "file=fat:rw:$UEFI_ROOT,format=raw" -m 128M -cpu qemu64 -serial stdio
} else {
    Write-Host "Launching QEMU in UEFI mode..." -ForegroundColor Green
    & "C:\Program Files\qemu\qemu-system-x86_64.exe" `
        -drive "if=pflash,format=raw,readonly=on,file=$EDK2" `
        -drive "file=fat:rw:$UEFI_ROOT,format=raw" `
        -m 128M -cpu qemu64 -serial stdio
}
