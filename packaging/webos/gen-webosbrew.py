#!/usr/bin/env python3
"""Generate webOS Homebrew Channel manifests + repository indexes for a release.

For each variant IPK in DIST_DIR this writes two files next to it:

  tv.niertv.app.<variant>.manifest.json   package manifest (ipkUrl, sha256, size)
  webosbrew-<variant>.json                repository index for Homebrew Channel

Both variants share one app id, and Homebrew Channel keys entries by
id + repository URL, so each variant gets its own repository index. Users add
the stable `releases/latest/download/webosbrew-<variant>.json` URL once and
Homebrew Channel picks up every future release automatically.

Usage: gen-webosbrew.py ROOT DIST_DIR GITHUB_REPO   (e.g. owner/NieR-TV)
"""
import hashlib
import json
import os
import sys

VARIANTS = {
    "modern": "webOS 24 and newer",
    "universal": "webOS 3 to 23",
}


def main():
    if len(sys.argv) != 4:
        sys.exit(__doc__)
    root, dist, repo = sys.argv[1:4]
    appinfo = json.load(open(os.path.join(root, "packaging", "webos", "appinfo.json"), encoding="utf-8"))
    app_id = appinfo["id"]
    ver = open(os.path.join(root, "VERSION"), encoding="utf-8").read().strip()
    src_url = f"https://github.com/{repo}"
    icon_url = f"https://raw.githubusercontent.com/{repo}/main/packaging/webos/icon.png"

    written = 0
    for variant, label in VARIANTS.items():
        ipk_name = f"{app_id}_{ver}_{variant}_arm.ipk"
        ipk_path = os.path.join(dist, ipk_name)
        if not os.path.isfile(ipk_path):
            print(f"skip {variant}: {ipk_name} not found")
            continue
        data = open(ipk_path, "rb").read()
        ipk_url = f"{src_url}/releases/download/v{ver}/{ipk_name}"
        title = appinfo["title"] if variant == "modern" else f"{appinfo['title']} (Universal)"
        manifest = {
            "id": app_id,
            "version": ver,
            "type": appinfo["type"],
            "title": title,
            "appDescription": f"Native Stremio client ({label})",
            "iconUri": icon_url,
            "sourceUrl": src_url,
            "rootRequired": False,
            "ipkUrl": ipk_url,
            "ipkHash": {"sha256": hashlib.sha256(data).hexdigest()},
            "ipkSize": len(data),
        }
        repo_index = {
            "paging": {"page": 1, "count": 1, "maxPage": 1, "itemsTotal": 1},
            "packages": [
                {
                    "id": app_id,
                    "title": title,
                    "iconUri": icon_url,
                    "manifestUrl": f"{src_url}/releases/download/v{ver}/{app_id}.{variant}.manifest.json",
                    "manifest": manifest,
                    "shortDescription": f"Native Stremio client ({label})",
                }
            ],
        }
        for name, body in (
            (f"{app_id}.{variant}.manifest.json", manifest),
            (f"webosbrew-{variant}.json", repo_index),
        ):
            with open(os.path.join(dist, name), "w", encoding="utf-8", newline="\n") as f:
                json.dump(body, f, indent=2)
                f.write("\n")
            written += 1
        print(f"webosbrew {variant}: {ipk_name} ({len(data)} bytes)")

    if written == 0:
        sys.exit("no IPKs found in " + dist)


if __name__ == "__main__":
    main()
