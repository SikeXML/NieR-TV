#!/usr/bin/env python3
"""Portable Windows x64 zip packager for Nier TV (nier-tv.exe + nier-p2p.exe + libmpv-2.dll + fonts)."""
import hashlib
import os
import shutil
import sys
import tempfile
import zipfile

def main():
    if len(sys.argv) < 5:
        sys.exit("Usage: pack.py ROOT APP_EXE P2P_EXE OUT_DIR [LIBMPV_DLL]")
    root, app_exe, p2p_exe, out_dir = sys.argv[1:5]
    mpv_dll = sys.argv[5] if len(sys.argv) > 5 else os.environ.get("LIBMPV_DLL", "")
    if not mpv_dll:
        for cand in (
            os.path.join(root, "build", "windows", "libmpv-2.dll"),
            os.path.expanduser("~/.cache/niertv/libmpv-2.dll"),
        ):
            if os.path.isfile(cand):
                mpv_dll = cand
                break

    ver = open(os.path.join(root, "VERSION"), encoding="utf-8").read().strip()
    stage = tempfile.mkdtemp(prefix="niertv-win-")
    try:
        pkg_root = os.path.join(stage, f"NierTV-{ver}-windows-x64")
        os.makedirs(pkg_root, exist_ok=True)
        shutil.copy2(app_exe, os.path.join(pkg_root, "nier-tv.exe"))
        if os.path.isfile(p2p_exe):
            shutil.copy2(p2p_exe, os.path.join(pkg_root, "nier-p2p.exe"))
        if mpv_dll and os.path.isfile(mpv_dll):
            shutil.copy2(mpv_dll, os.path.join(pkg_root, "libmpv-2.dll"))
        else:
            print("WARNING: libmpv-2.dll not found locally (UI works; set LIBMPV_DLL for video playback)")

        fonts_src = os.path.join(root, "assets", "fonts")
        if os.path.isdir(fonts_src):
            shutil.copytree(fonts_src, os.path.join(pkg_root, "assets", "fonts"))

        os.makedirs(out_dir, exist_ok=True)
        out_zip = os.path.join(out_dir, f"NierTV_{ver}_windows_x64.zip")
        with zipfile.ZipFile(out_zip, "w", compression=zipfile.ZIP_DEFLATED, compresslevel=9) as zf:
            for dp, ds, fs in os.walk(stage):
                ds.sort()
                fs.sort()
                for fn in fs:
                    full = os.path.join(dp, fn)
                    rel = os.path.relpath(full, stage).replace("\\", "/")
                    zf.write(full, rel)

        data = open(out_zip, "rb").read()
        sha = hashlib.sha256(data).hexdigest()
        with open(out_zip + ".sha256", "w", encoding="utf-8", newline="\n") as f:
            f.write(sha + "\n")
        print(f"Packaged: {out_zip} ({len(data)/1048576:.2f} MB)")
    finally:
        shutil.rmtree(stage, ignore_errors=True)

if __name__ == "__main__":
    main()
