"""The first download of the voice model keeps everything else in the folder."""
import os

import pytest

import swap
from engines import supertonic_model as sm


def _hub(monkeypatch, work):
    import huggingface_hub
    monkeypatch.setattr(huggingface_hub, "snapshot_download", work)
    monkeypatch.delenv("SUPERTONIC_OFFLINE", raising=False)


def _model(local_dir, **_):
    from pathlib import Path
    for name in ("onnx/tts.json", "voice_styles/F1.json", "config.json", ".cache/huggingface/x"):
        f = Path(local_dir, name)
        f.parent.mkdir(parents=True, exist_ok=True)
        f.write_text("new")


def test_neighbours_stay(tmp_path, monkeypatch):
    home = tmp_path / "supertonic3"
    for name in ("piper/voice.onnx", "onnx/old.onnx", "usage.json"):
        (home / name).parent.mkdir(parents=True, exist_ok=True)
        (home / name).write_text("old")
    _hub(monkeypatch, _model)
    sm.download(home)
    assert (home / "piper/voice.onnx").read_text() == "old"
    assert (home / "usage.json").read_text() == "old"
    assert [p.name for p in (home / "onnx").iterdir()] == ["tts.json"]
    assert (home / "voice_styles/F1.json").exists()
    assert [p.name for p in tmp_path.iterdir()] == ["supertonic3"]
    assert sm.status() is None


def test_a_broken_download_keeps_its_files_and_says_why(tmp_path, monkeypatch):
    home, seen = tmp_path / "supertonic3", []

    def broken(local_dir, **_):
        _model(local_dir)
        seen.append(sm.status())
        raise OSError("no internet")

    _hub(monkeypatch, broken)
    with pytest.raises(sm.ModelDownloadError, match="huggingface.co"):
        sm.download(home)
    assert (tmp_path / ".supertonic3.part/onnx/tts.json").exists()
    assert "of 401 MB" in seen[0] and sm.status() is None


def test_the_library_uses_this_download():
    from engines import supertonic
    assert supertonic._loader.download_model is sm.download


def test_swap_waits_for_a_reader(tmp_path, monkeypatch):
    (tmp_path / "a").write_text("1")
    real, calls = os.replace, []

    def busy(a, b):
        calls.append(1)
        if len(calls) < 3:
            raise PermissionError
        real(a, b)

    monkeypatch.setattr(swap.os, "replace", busy)
    swap.replace(tmp_path / "a", tmp_path / "b")
    assert (tmp_path / "b").read_text() == "1" and len(calls) == 3


def test_a_driver_that_refuses_the_model_gives_the_cpu(monkeypatch):
    from engines import supertonic as st

    class Fake:
        class tts:
            class model:
                class text_processor:
                    validate_text = staticmethod(lambda text: (True, []))

    def load(providers):
        if providers[0] != "CPUExecutionProvider":
            raise Exception("the driver says no")
        return Fake()

    monkeypatch.setattr(st, "Session", load)
    eng = st.SupertonicEngine(["DmlExecutionProvider", "CPUExecutionProvider"])
    monkeypatch.setattr(eng, "_start_cpu_reaper", lambda: None)
    eng.validate_text("Hello.")
    assert not eng.using_gpu() and eng.any_session() is eng._cpu
