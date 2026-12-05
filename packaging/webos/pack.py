#!/usr/bin/env python3
"""Standalone webOS IPK packager for Nier TV (modern & universal variants)."""
import gzip
import hashlib
import io
import json
import os
import shutil
import sys
import tarfile
import tempfile
import time

def main():
    if len(sys.argv) < 5:
        sys.exit("Usage: pack.py ROOT BIN VARIANT OUT_DIR")
    root, bin_path, variant, out_dir = sys.argv[1:5]
    appinfo_path = os.path.join(root, "packaging", "webos", "appinfo.json")
    appinfo = json.load(open(appinfo_path, encoding="utf-8"))
    app_id = appinfo["id"]
    ver = open(os.path.join(root, "VERSION"), encoding="utf-8").read().strip()
    appinfo["version"] = ver

    stage = tempfile.mkdtemp(prefix="niertv-ipk-")
    try:
        app_dir = os.path.join(stage, "data", "usr", "palm", "applications", app_id)
        pkg_dir = os.path.join(stage, "data", "usr", "palm", "packages", app_id)
        os.makedirs(app_dir, exist_ok=True)
        os.makedirs(pkg_dir, exist_ok=True)

        with open(os.path.join(app_dir, "appinfo.json"), "w", encoding="utf-8", newline="\n") as f:
            json.dump(appinfo, f, indent=2)
            f.write("\n")

        pkginfo = {"id": app_id, "version": ver, "app": app_id}
        with open(os.path.join(pkg_dir, "packageinfo.json"), "w", encoding="utf-8", newline="\n") as f:
            json.dump(pkginfo, f, indent=2)
            f.write("\n")

        # nier-tv (appinfo "main") is the launcher: it needs only glibc and loads the app,
        # libnier_webos.so, into its own process (crates/nier-webos-launcher).
        shutil.copy2(bin_path, os.path.join(app_dir, "nier-tv"))
        app_lib = os.path.join(os.path.dirname(bin_path), "libnier_webos.so")
        if not os.path.isfile(app_lib):
            sys.exit(f"missing {app_lib}: build it with cargo build -p nier-webos --lib")
        shutil.copy2(app_lib, os.path.join(app_dir, "libnier_webos.so"))

        # Icons
        for icon in ("icon.png", "largeIcon.png"):
            src = os.path.join(root, "packaging", "webos", icon)
            if os.path.isfile(src):
                shutil.copy2(src, os.path.join(app_dir, icon))

        # Fonts only (zero bloat assets)
        fonts_src = os.path.join(root, "assets", "fonts")
        if os.path.isdir(fonts_src):
            shutil.copytree(fonts_src, os.path.join(app_dir, "assets", "fonts"))

        # Isolated pure-Rust P2P helper (zero proprietary shared libraries)
        p2p_bin = os.path.join(os.path.dirname(bin_path), "nier-p2p")
        if os.path.isfile(p2p_bin):
            shutil.copy2(p2p_bin, os.path.join(app_dir, "nier-p2p"))

        def make_tar_gz(src_root):
            buf = io.BytesIO()
            now = int(time.time())
            with gzip.GzipFile(fileobj=buf, mode="wb", mtime=now) as gz, \
                 tarfile.open(fileobj=gz, mode="w", format=tarfile.GNU_FORMAT) as tf:
                for dp, ds, fs in os.walk(src_root):
                    ds.sort()
                    fs.sort()
                    for name in ds + fs:
                        full = os.path.join(dp, name)
                        rel = os.path.relpath(full, src_root).replace("\\", "/")
                        is_dir = os.path.isdir(full)
                        ti = tarfile.TarInfo(rel + "/" if is_dir else rel)
                        ti.uid = ti.gid = 0
                        ti.uname = ti.gname = "root"
                        ti.mtime = now
                        if is_dir:
                            ti.type = tarfile.DIRTYPE
                            ti.mode = 0o755
                            tf.addfile(ti)
                        else:
                            ti.size = os.path.getsize(full)
                            is_exec = rel.endswith(("/nier-tv", "/nier-p2p", ".so"))
                            ti.mode = 0o755 if is_exec else 0o644
                            with open(full, "rb") as fh:
                                tf.addfile(ti, fh)
            return buf.getvalue()

        installed_size = sum(
            os.path.getsize(os.path.join(dp, fn))
            for dp, _, fns in os.walk(os.path.join(stage, "data"))
            for fn in fns
        )

        ctl_dir = os.path.join(stage, "ctl")
        os.makedirs(ctl_dir, exist_ok=True)
        control_txt = (
            f"Package: {app_id}\n"
            f"Version: {ver}\n"
            f"Section: misc\n"
            f"Priority: optional\n"
            f"Architecture: arm\n"
            f"Installed-Size: {installed_size}\n"
            f"Maintainer: Nier TV\n"
            f"Description: Nier TV ({variant})\n"
            f"webOS-Package-Format-Version: 2\n"
            f"webOS-Packager-Version: 1.0\n"
        )
        with open(os.path.join(ctl_dir, "control"), "w", encoding="utf-8", newline="\n") as f:
            f.write(control_txt)

        dtar = make_tar_gz(os.path.join(stage, "data"))
        ctar = make_tar_gz(ctl_dir)
        now = int(time.time())

        ar = bytearray(b"!<arch>\n")
        for member_name, body in (
            ("debian-binary", b"2.0\n"),
            ("control.tar.gz", ctar),
            ("data.tar.gz", dtar),
        ):
            hdr = (
                member_name.ljust(16)
                + str(now).ljust(12)
                + "0".ljust(6)
                + "0".ljust(6)
                + "100644".ljust(8)
                + str(len(body)).ljust(10)
                + "`\n"
            ).encode("ascii")
            ar += hdr + body + (b"\n" if len(body) & 1 else b"")

        os.makedirs(out_dir, exist_ok=True)
        out_ipk = os.path.join(out_dir, f"{app_id}_{ver}_{variant}_arm.ipk")
        with open(out_ipk, "wb") as f:
            f.write(ar)
        sha = hashlib.sha256(ar).hexdigest()
        with open(out_ipk + ".sha256", "w", encoding="utf-8", newline="\n") as f:
            f.write(sha + "\n")
        print(f"Packaged: {out_ipk} ({len(ar)/1048576:.2f} MB, unpacked {installed_size/1048576:.2f} MB)")
    finally:
        shutil.rmtree(stage, ignore_errors=True)

if __name__ == "__main__":
    main()
