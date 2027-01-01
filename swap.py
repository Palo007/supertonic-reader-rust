"""Put a finished file in the place of the old one.

Windows refuses while another program has the old file open, also a virus scanner that only
reads it. This is over after a moment. Without the second try, a setting was not saved.
"""
import os
import time


def replace(new, old, wait: float = 2.0) -> None:
    end = time.monotonic() + wait
    while True:
        try:
            return os.replace(new, old)
        except PermissionError:
            if time.monotonic() > end:
                raise
            time.sleep(0.02)
