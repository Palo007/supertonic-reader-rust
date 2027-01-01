<#
.SYNOPSIS
    Builds the window (rust\) for the package: build\rust\dist\supertonic-window.exe

.DESCRIPTION
    Not the same as `cargo build --release`: no folder names of this PC stay in
    the program (Rust writes source paths into panic messages), and the output
    is in build\, so a window that runs from rust\target keeps running.
#>
$ErrorActionPreference = "Stop"
$Root  = Split-Path -Parent $PSScriptRoot
$Out   = Join-Path $Root "build\rust"
$Cargo = if ($env:CARGO_HOME) { $env:CARGO_HOME } else { Join-Path $env:USERPROFILE ".cargo" }

if (-not (Test-Path (Join-Path $Root "rust\shaders"))) { python (Join-Path $Root "rust\setup.py") }

# CARGO_ENCODED_RUSTFLAGS hides RUSTFLAGS, and a PC can need those to link. Keep them.
$flags = @("$env:RUSTFLAGS" -split '\s+' | Where-Object { $_ }) +
         @("--remap-path-prefix=$Cargo=cargo", "--remap-path-prefix=$Root=src")
$before = $env:CARGO_ENCODED_RUSTFLAGS
$env:CARGO_ENCODED_RUSTFLAGS = $flags -join [char]0x1f
Push-Location (Join-Path $Root "rust")     # .cargo\config.toml works only from here
try { & cargo build --profile dist --locked --target-dir $Out } finally { Pop-Location; $env:CARGO_ENCODED_RUSTFLAGS = $before }
if ($LASTEXITCODE -ne 0) { throw "cargo build failed." }

$exe = Join-Path $Out "dist\supertonic-window.exe"
$raw = [Text.Encoding]::GetEncoding(28591).GetString([IO.File]::ReadAllBytes($exe))
foreach ($p in @($env:USERPROFILE, $Root)) {
    foreach ($q in @($p, $p.Replace('\', '/'))) {
        if ($raw.IndexOf($q, [StringComparison]::OrdinalIgnoreCase) -ge 0) { throw "The program contains the folder name $q" }
    }
}
Write-Host "$exe  ($([math]::Round((Get-Item $exe).Length / 1MB, 1)) MB)"
