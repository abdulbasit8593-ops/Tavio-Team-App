"""Make flow/Tavio-Flow-Extension.zip from flow/extension (for a person who installs the extension by hand on another
computer: unzip it, then "Load unpacked" on the folder Tavio-Flow-Extension inside).

    python flow/zip_extension.py [out.zip]

The zip is rebuilt from scratch every time, with fixed dates, so the same files always give the same zip.
"""
import json
import sys
import zipfile
from pathlib import Path

HERE = Path(__file__).resolve().parent
SRC = HERE / "extension"
TOP = "Tavio-Flow-Extension"


def main() -> None:
    out = Path(sys.argv[1]) if len(sys.argv) > 1 else HERE / "Tavio-Flow-Extension.zip"
    manifest = json.loads((SRC / "manifest.json").read_text(encoding="utf-8"))
    files = sorted(p for p in SRC.rglob("*") if p.is_file())
    out.parent.mkdir(parents=True, exist_ok=True)
    with zipfile.ZipFile(out, "w", zipfile.ZIP_DEFLATED, compresslevel=9) as z:
        for p in files:
            info = zipfile.ZipInfo(f"{TOP}/{p.relative_to(SRC).as_posix()}", date_time=(2026, 1, 1, 0, 0, 0))
            info.compress_type = zipfile.ZIP_DEFLATED
            info.external_attr = 0o644 << 16
            z.writestr(info, p.read_bytes())
    print(f"{out} : {manifest['name']} {manifest['version']}, {len(files)} files, {out.stat().st_size:,} bytes")


if __name__ == "__main__":
    main()
