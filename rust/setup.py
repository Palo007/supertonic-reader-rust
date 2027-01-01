"""Make the files that are not in git, for rust/ and, when it is there, for tools/gpui_spike/.

Run this once after a fresh clone, before the first `cargo build`:

    python rust/setup.py

1. shaders/   GPUI wants fxc.exe from the Windows SDK. This PC has no SDK, so
              we compile the shaders with the d3dcompiler_47.dll of Windows.
2. vendor/    Only the old test window (tools/gpui_spike) needs it: a copy of
              gpui_renderer_d3d11 with a switch to draw with the processor.
"""
import ctypes, re, shutil, subprocess, sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
APP, SPIKE = ROOT / "rust", ROOT / "tools/gpui_spike"
CRATE = "gpui_renderer_d3d11-0.3.0"
P = ctypes.c_void_p


def crate_dir() -> Path:
    find = lambda: next((Path.home() / ".cargo/registry/src").glob(f"*/{CRATE}"), None)
    if not find():      # a fresh PC: let cargo download the crates first
        subprocess.run(["cargo", "fetch"], cwd=APP, check=True)
    return find() or sys.exit(f"{CRATE} is not in the cargo registry")


def blob(b) -> bytes:
    vt = ctypes.cast(ctypes.cast(b, ctypes.POINTER(P))[0], ctypes.POINTER(P))
    ptr = ctypes.WINFUNCTYPE(P, P)(vt[3])(b)
    size = ctypes.WINFUNCTYPE(ctypes.c_size_t, P)(vt[4])(b)
    return ctypes.string_at(ptr, size)


def shaders(src: Path, outs: list[Path]) -> None:
    listed = re.search(r"const SHADER_MODULES[^=]*=\s*(?:&)?\[(.*?)\];", (src / "build.rs").read_text(), re.S)
    mods = re.findall(r'"(\w+)"', listed[1])
    code = (src / "src/shaders.hlsl").read_bytes()
    comp = ctypes.WinDLL("d3dcompiler_47").D3DCompile
    comp.argtypes = [ctypes.c_char_p, ctypes.c_size_t, ctypes.c_char_p, P, P, ctypes.c_char_p,
                     ctypes.c_char_p, ctypes.c_uint, ctypes.c_uint, P, P]
    for out in outs:
        out.mkdir(parents=True, exist_ok=True)
    for m in mods:
        for stage, suf in (("vertex", "vs"), ("fragment", "ps")):
            c, e = P(), P()
            hr = comp(code, len(code), b"shaders.hlsl", None, None, f"{m}_{stage}".encode(),
                      f"{suf}_4_1".encode(), 1 << 15, 0, ctypes.byref(c), ctypes.byref(e))
            if hr:
                sys.exit(f"{m}_{stage}: {blob(e).decode() if e else hex(hr & 0xffffffff)}")
            for out in outs:
                (out / f"{m}_{suf}.cso").write_bytes(blob(c))
    print(f"{len(mods) * 2} shaders -> " + ", ".join(str(o.relative_to(ROOT)) for o in outs))


def vendor(src: Path) -> None:
    """The renderer of the test window, with the SPIKE_CPU_DRAW switch."""
    dst = SPIKE / "vendor/gpui_renderer_d3d11"
    f = dst / "src/directx_devices.rs"
    if f.exists() and "SPIKE_CPU_DRAW" in f.read_text(encoding="utf-8"):
        return print("vendor is already there")
    shutil.copytree(src, dst, dirs_exist_ok=True)
    text = f.read_text(encoding="utf-8")   # newlines become \n
    new, n = re.subn(PATCH_AT, lambda m: m[0] + PATCH, text, count=1)
    if n != 1:
        sys.exit("vendor: the place to patch was not found")
    f.write_text(new, encoding="utf-8", newline="\n")
    print("vendor ->", dst.relative_to(ROOT))


PATCH_AT = r"        if let Ok\(desc\) = unsafe \{ adapter\.GetDesc1\(\) \} \{\n"
PATCH = """            // Spike only: draw with the CPU (Windows' software adapter).
            if std::env::var_os("SPIKE_CPU_DRAW").is_some() && desc.Flags & 2 == 0 { continue; }
"""

if __name__ == "__main__":
    crate = crate_dir()
    spike = SPIKE.is_dir()      # the public project does not have the test window
    shaders(crate, [APP / "shaders"] + [SPIKE / "shaders"] * spike)
    if spike:
        vendor(crate)
