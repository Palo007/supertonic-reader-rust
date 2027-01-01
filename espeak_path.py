"""espeak-ng ends the whole program when its data folder has a letter like "č" in the path.

It opens files with the old Windows code page. So C:\\Users\\Ján\\... does not work, and the
server stops at the first Slovak word. The app starts in its own folder, so a path from
there has plain letters only. Three packages open espeak-ng, each in its own way.
"""
import importlib.util
import os
from pathlib import Path


def plain(path) -> str:
    """The same folder with a name that espeak-ng can read."""
    path = str(path)
    if path.isascii():
        return path
    try:
        short = os.path.relpath(path)
    except ValueError:          # another drive
        return path
    return short if short.isascii() else path


def fix() -> None:
    """phonemizer (the Slovak rules, Kokoro) and Piper get the plain path."""
    from phonemizer.backend.espeak.api import EspeakAPI
    start = EspeakAPI.__init__

    def init(self, library, data_path):
        start(self, library, None if data_path is None else plain(data_path))

    EspeakAPI.__init__ = init
    if importlib.util.find_spec("piper"):
        from piper import phonemize_espeak
        begin = phonemize_espeak.EspeakPhonemizer.__init__

        def init_piper(self, espeak_data_dir=phonemize_espeak.ESPEAK_DATA_DIR):
            begin(self, plain(espeak_data_dir))

        phonemize_espeak.EspeakPhonemizer.__init__ = init_piper


# Most PCs do not need it, and the imports take time.
if not str(Path(__file__).resolve()).isascii():
    try:
        fix()
    except ImportError:         # no espeak-ng here: slovak.py and the engines say so themselves
        pass
