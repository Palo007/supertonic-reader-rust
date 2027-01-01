"""espeak-ng stops the program when its data folder has a letter like "č" in the path."""
import shutil
import subprocess
import sys
from pathlib import Path

import pytest

import espeak_path

ROOT = Path(__file__).resolve().parent.parent


def test_plain_path(tmp_path, monkeypatch):
    app = tmp_path / "Ján Ťažký"
    (app / "data").mkdir(parents=True)
    monkeypatch.chdir(app)
    assert espeak_path.plain(app / "data") == "data"
    assert espeak_path.plain(r"C:\plain") == r"C:\plain"


def test_slovak_rules_work_in_such_a_folder(tmp_path):
    loader = pytest.importorskip("espeakng_loader")
    app = tmp_path / "Ján Ťažký"
    app.mkdir()
    shutil.copy(ROOT / "espeak_path.py", app)
    shutil.copytree(loader.get_data_path(), app / "espeak")
    code = ("import sys; sys.path.insert(0, '.'); import espeak_path, espeakng_loader as e\n"
            "from phonemizer.backend import EspeakBackend\n"
            "from phonemizer.backend.espeak.wrapper import EspeakWrapper as W\n"
            "from pathlib import Path\n"
            "W.set_library(e.get_library_path()); W.set_data_path(str(Path('espeak').resolve()))\n"
            "assert EspeakBackend('sk').phonemize(['dobre'])[0].strip()")
    done = subprocess.run([sys.executable, "-c", code], cwd=app, capture_output=True)
    assert done.returncode == 0, done.stderr[-800:]
