"""Extract only the two Wi-Fi settings for the board's private build directory."""
import os
from pathlib import Path
import shlex
import sys


def credentials(path):
    # Read only literal assignments. Never source an .envrc or execute hooks.
    keys = ("WIFI_SSID", "WIFI_PASSWORD")
    values = {}
    if path.is_file():
        for line in path.read_text().splitlines():
            line = line.strip().removeprefix("export ").lstrip()
            key, sep, raw = line.partition("=")
            if sep and key.strip() in keys:
                fields = shlex.split(raw, comments=True)
                if len(fields) != 1:
                    raise ValueError(f"Expected a single quoted or literal value for {key.strip()}")
                values[key.strip()] = fields[0]
    elif path.name != ".env":
        raise ValueError(f"Wi-Fi settings file missing: {path}")
    name, password = (values.get(k, os.environ.get(k, "")).encode() for k in keys)
    if not (1 <= len(name) <= 32 and 8 <= len(password) <= 63) or b"\0" in name + password:
        raise ValueError("Set WIFI_SSID (1–32 bytes) and WIFI_PASSWORD (8–63 bytes) for 2.4 GHz WPA2.")
    return name, password


def prepare(path, out):
    name, password = credentials(path)
    for filename, data in (("ssid", name), ("password", password)):
        with open(out / filename, "wb", opener=lambda p, flags: os.open(p, flags, 0o600)) as f:
            f.write(data)


if __name__ == "__main__":
    try:
        prepare(Path(sys.argv[1]), Path(sys.argv[2]))
    except (ValueError, OSError) as exc:
        sys.exit(str(exc))
