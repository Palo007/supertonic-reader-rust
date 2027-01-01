<#
.SYNOPSIS
    Prepares a clean Windows PC to run installer\build.ps1.

.DESCRIPTION
    build.ps1 copies site-packages from .venv and compiles the window in rust\.
    This script makes .venv from pinned inputs and checks the other tools:

      1. .venv on Python 3.13 (from python.org, with tcl/tk: the old web window
         and some tests use tkinter);
      2. every package from requirements-lock.txt, installed with --no-deps so pip
         can never swap onnxruntime-directml for plain onnxruntime;
      3. a check that Rust (GNU toolchain) and its linker are there;
      4. a check that Inno Setup 6 is installed (only needed for the final EXE).

    Safe to run again: it reuses what is already there and correct.

.EXAMPLE
    powershell -ExecutionPolicy Bypass -File installer\setup-build-env.ps1
    powershell -ExecutionPolicy Bypass -File installer\build.ps1
#>
[CmdletBinding()]
param(
    # Interpreter to build the venv from. Default: the py launcher's 3.13.
    [string] $Python = ""
)

$ErrorActionPreference = "Stop"
Set-StrictMode -Version Latest
function Step($text) { Write-Host "`n=== $text" -ForegroundColor Cyan }
function Note($text) { Write-Host "    $text" -ForegroundColor DarkGray }

$Root  = Split-Path -Parent $PSScriptRoot
$Venv  = Join-Path $Root ".venv"
$VenvPy = Join-Path $Venv "Scripts\python.exe"

# ------------------------------------------------------------- 1. venv ------
Step "Python 3.13 virtual environment"
if (-not (Test-Path $VenvPy)) {
    if (-not $Python) {
        if (Get-Command py -EA SilentlyContinue) { $exe = "py"; $pre = @("-3.13") }
        else { $exe = "python"; $pre = @() }
    } else { $exe = $Python; $pre = @() }
    $ver = (& $exe @pre -c "import sys;print('%d.%d' % sys.version_info[:2])").Trim()
    if ($ver -ne "3.13") {
        throw "Need Python 3.13 (found '$ver'). Install it from https://www.python.org/downloads/ with 'tcl/tk and IDLE' ticked."
    }
    & $exe @pre -m venv $Venv
    if ($LASTEXITCODE -ne 0) { throw "python -m venv failed." }
    Note "created $Venv"
} else { Note "reusing $Venv" }

& $VenvPy -c "import tkinter" 2>$null
if ($LASTEXITCODE -ne 0) {
    throw "This Python has no tkinter. Reinstall Python 3.13 from python.org with 'tcl/tk and IDLE' ticked, delete .venv, run again."
}

# --------------------------------------------------------- 2. packages ------
Step "Packages from requirements-lock.txt (--no-deps)"
& $VenvPy -m pip install --upgrade pip --quiet
& $VenvPy -m pip install --no-deps -r (Join-Path $Root "requirements-lock.txt")
if ($LASTEXITCODE -ne 0) { throw "pip install failed." }
Note "pip may say onnxruntime is missing: expected, onnxruntime-directml provides it."
$prov = (& $VenvPy -c "import onnxruntime as o;print(','.join(o.get_available_providers()))").Trim()
Note "onnxruntime providers: $prov"
if ($prov -notmatch "DmlExecutionProvider") { Write-Warning "No DirectML provider - the GPU path will be missing." }

# --------------------------------------------------------------- 3. Rust ------
Step "Rust with the GNU toolchain"
if (-not (Get-Command cargo -EA SilentlyContinue)) {
    Write-Warning "No cargo. Install Rust from https://rustup.rs, then: rustup default stable-x86_64-pc-windows-gnu"
} else { Note (& rustc -vV | Select-String "host|release" | Out-String).Trim() }
foreach ($tool in "gcc", "dlltool", "windres") {
    if (-not (Get-Command $tool -EA SilentlyContinue)) {
        Write-Warning "$tool is not in PATH. It comes with w64devkit: https://github.com/skeeto/w64devkit"
    }
}

# ------------------------------------------------------- 4. Inno Setup ------
Step "Inno Setup 6 (only for the final EXE)"
$iscc = @(
    "$env:LOCALAPPDATA\Programs\Inno Setup 6\ISCC.exe"
    "${env:ProgramFiles(x86)}\Inno Setup 6\ISCC.exe"
    "$env:ProgramFiles\Inno Setup 6\ISCC.exe"
) | Where-Object { Test-Path $_ } | Select-Object -First 1
if ($iscc) { Note "found $iscc" }
else { Write-Warning "Not installed. Install it with:  winget install -e --id JRSoftware.InnoSetup" }

Step "Ready. Next:"
Write-Host "    powershell -ExecutionPolicy Bypass -File installer\build.ps1" -ForegroundColor Green
