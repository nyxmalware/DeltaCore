$ErrorActionPreference = 'Stop'

$root = Split-Path -Parent $PSScriptRoot
$isoRoot = Join-Path $root 'build\iso_root'
$bootLimine = Join-Path $isoRoot 'boot\limine'
$kernel = Join-Path $root 'target\x86_64-solaros\release\solaros_kernel64'

if (-not (Test-Path $kernel)) {
    throw "Kernel artifact not found: $kernel. Run cargo build first."
}

Remove-Item -Recurse -Force $isoRoot -ErrorAction SilentlyContinue
New-Item -ItemType Directory -Force $bootLimine | Out-Null

Copy-Item $kernel (Join-Path $isoRoot 'kernel.elf')
Copy-Item (Join-Path $root 'limine.cfg') (Join-Path $bootLimine 'limine.cfg')
Copy-Item (Join-Path $root 'limine-binary\limine-bios.sys') (Join-Path $bootLimine 'limine-bios.sys')
Copy-Item (Join-Path $root 'limine-binary\limine-bios-cd.bin') (Join-Path $bootLimine 'limine-bios-cd.bin')

Write-Host "Prepared ISO root: $isoRoot"
