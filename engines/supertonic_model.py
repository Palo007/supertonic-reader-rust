"""The first download of the Supertonic model (about 400 MB).

The library has its own download, but it ends with `rmtree` of ~/.cache/supertonic3. This app
keeps the other voices, the local model and the sound cache in that same folder, so all of
them were gone. It also threw a broken download away. This one moves in only the files of the
model, keeps the finished files of a broken download, and goes on from there.
"""
import os
import shutil
from pathlib import Path

import swap

SIZE = 401_000_000
#: The folder that is moved last. The library looks only for the files in it.
LAST = "onnx"
#: The folder of the download that runs now.
_now: Path | None = None


class ModelDownloadError(RuntimeError):
    """The voice model is not here, and the download did not work."""


def _bytes(part: Path) -> int:
    done = 0
    for folder, _dirs, files in os.walk(part):
        for name in files:
            try:
                done += os.path.getsize(os.path.join(folder, name))
            except OSError:
                pass
    return done


def status() -> str | None:
    """For the window: what the first read waits for."""
    part = _now
    if part is None:
        return None
    done = _bytes(part)
    return f"The voice comes from the internet, only this one time: {min(done, SIZE) // 1_000_000} of {SIZE // 1_000_000} MB."


def download(model_dir, model_name=None) -> None:
    """In place of `supertonic.loader.download_model`."""
    global _now
    from supertonic import config

    home = Path(model_dir)
    part = home.parent / f".{home.name}.part"
    if os.environ.get("SUPERTONIC_OFFLINE", "").strip().lower() in ("1", "true", "yes", "on"):
        raise ModelDownloadError("The voice model is not on this PC, and SUPERTONIC_OFFLINE is set.")
    home.mkdir(parents=True, exist_ok=True)
    free = shutil.disk_usage(home).free
    # The hub starts a broken file again under a new name.
    for old in part.glob(".cache/huggingface/download/**/*.incomplete"):
        old.unlink(missing_ok=True)
    if free < SIZE - _bytes(part) + 200_000_000:
        raise ModelDownloadError(f"The voice model needs 600 MB on the disk, and {free // 1_000_000} MB are free.")
    _now = part
    try:
        from huggingface_hub import snapshot_download
        snapshot_download(repo_id=config.get_model_repo(model_name or config.DEFAULT_MODEL),
                          revision=config.get_model_revision(model_name or config.DEFAULT_MODEL),
                          local_dir=str(part), token=False)
        names = [p for p in part.iterdir() if p.name != ".cache"]
        for new in sorted(names, key=lambda p: p.name == LAST):
            old = home / new.name
            if old.is_dir():
                shutil.rmtree(old)
            swap.replace(new, old)
        shutil.rmtree(part, ignore_errors=True)
    except Exception as exc:
        print(f"Model download failed: {type(exc).__name__}: {exc}", flush=True)
        raise ModelDownloadError(
            "The voice model did not come from the internet (huggingface.co). Check the "
            "connection, then read again. Finished files are kept.") from exc
    finally:
        _now = None
