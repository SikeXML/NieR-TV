<p align="center">
  <img src="assets/icon.png" alt="Nier TV" width="128" />
</p>

<h1 align="center">Nier TV</h1>

<p align="center">
  <strong>Ultra-minimal, 60 fps native Rust Stremio client</strong> for <strong>LG webOS (3.x–26)</strong>, <strong>Windows (x64)</strong>, and <strong>Android (Android TV + Phones/Tablets)</strong>.<br/>
  Zero Electron. Zero Chromium webviews. Zero proprietary binaries. Built-in on-demand streaming engine.
</p>

<p align="center">
  <img src="docs/screenshots/home.jpg" alt="Nier TV Home Screen" width="100%" />
</p>

---

## Why Nier TV?

Most Stremio clients on TVs and desktops are heavy Electron or webOS Chromium web apps that burn hundreds of megabytes of RAM, stutter while scrolling posters on TV hardware, require a separate background streaming server, or break RTL subtitles and skip timers. **Nier TV** is engineered from scratch in Rust as a dedicated native OpenGL client:

| Capability | Typical Web / Electron TV Clients | Nier TV |
|---|---|---|
| **UI Engine & Footprint** | Chromium / Electron webview (~250–600 MB RAM, GC pauses on TV remotes) | **Native Rust + batched OpenGL (GLES2 / Desktop 3.3 Core)** — locked 60 fps, ~5 MB webOS IPK, tiered GPU texture cache |
| **On-Demand Streaming** | Requires external `stremio-server` / Node.js daemon or closed-source engines | **Built-in pure-Rust streaming helper** — spawned strictly on demand (**0 MB idle RAM** when playing direct HTTPS streams) |
| **Instant Playback** | Click title → wait for every addon → scroll walls of messy stream names | **Tap OK = Instant Play** from your preferred addon & target quality · **Hold OK = Full Streams Drawer** grouped by addon |
| **Skip Intro / Recap / Credits** | Often missing on major shows or broken on anime (`kitsu:` IDs) | **3-source parallel engine (IntroDB + TheIntroDB v2 + AniSkip via ARM v2)** (~0.15s lookup, 15s pause-aware button, jumps to next episode on end-credits) |
| **Subtitles & Languages** | Broken RTL shaping, boxed captions, flat ungrouped lists, manual guesswork | **Native `cosmic-text` multilingual & RTL shaping**, plain white outlined text, **2-level language-grouped picker**, **Auto Sync + Manual Sync (`±0.2s`)** |
| **Original Audio Track** | Defaults to random dub tracks or mislabeled `und` tracks | **Automatic original-language resolver** (Cinemeta + AniList/Kitsu + Wikidata `P364`) — picks original audio automatically & skips commentary |
| **Franchise Discovery** | Generic "Similar" filler rows | **True same-franchise "Other Shows"** — chronological seasons, sequels, OVAs, and movies via ARM v2 + AniList + Kitsu + Wikidata |
| **Platform Coverage** | Separate codebases per device; older LG TVs abandoned | **One Rust core** across **LG webOS 3.x–26**, **Windows 10/11**, **Android TV / Google TV**, and **Android Phones & Tablets** |
| **Account & Privacy** | Telemetry, bloat screens, single-profile lock-in | **Full Stremio Cloud Sync** (QR link + email/password, addons, 2-way Continue Watching & Library), **multi-profile support**, zero telemetry |

---

## Screenshots

### Title Detail & Episodes
Full-bleed backdrop, IMDb metadata, original-language badge, 4 clean actions (**Play / Hold for Streams · Trailer · Library · Other Shows**), season selector, and episode cards with thumbnails.
![Title Detail & Episodes](docs/screenshots/detail.jpg)

### Franchise-Aware "Other Shows"
Every related season, OVA, sequel, and film in chronological order — zero unrelated genre filler.
![Other Shows Franchise Grid](docs/screenshots/other_shows.jpg)

### Native Player, Outlined Subtitles & 15s Skip Intro
Hardware-accelerated playback (LG Luna native plane / `libmpv` 4K HDR OpenGL / Media3 ExoPlayer), bottom-anchored outlined multilingual subtitles, auto-sync indicator, and pause-aware **Skip Intro / Recap / Credits**.
![Native Player with Subtitles and Skip Intro](docs/screenshots/player.jpg)

### Clean Two-Column Settings
All playback, subtitle, profile, addon, and cache controls on one calm screen — no nested submenus or clutter.
![Settings](docs/screenshots/settings.png)

---

## Supported Platforms

| Platform | Release Artifact | Video Backend | Input |
|---|---|---|---|
| **LG webOS 24–26** | `tv.niertv.app_<ver>_modern_arm.ipk` | Native Luna hardware plane | Magic Remote, D-pad, scroll wheel |
| **LG webOS 3.x–23** | `tv.niertv.app_<ver>_universal_arm.ipk` | Luna + `libAcbAPI` fallback (glibc 2.17 ABI) | Magic Remote, D-pad, scroll wheel |
| **Windows 10/11 (x64)** | `NierTV_<ver>_windows_x64.zip` | `libmpv` OpenGL (D3D11/DXVA2 4K HDR) | Keyboard, Mouse, XInput Gamepad |
| **Android TV & Mobile** | `NierTV_<ver>_android_universal.apk` | AndroidX Media3 / ExoPlayer (`arm64-v8a` + `armeabi-v7a`) | TV Remote D-pad, Touch, Soft Keyboard |

---

## Installing

### LG webOS

**Which version?** Check **Settings → General → System → TV Information → webOS TV Version**.

| Your TV | Variant |
|---|---|
| webOS 24 / 25 / 26 (2024+ models, or older TVs upgraded to webOS 24+) | **Modern** |
| webOS 3.x – 23 (2016–2023 models) | **Universal** |

#### Option A — Homebrew Channel (easiest, auto-updates)
Requires [Homebrew Channel](https://www.webosbrew.org/) (rooted TV, or Dev Mode with Homebrew Channel installed).

1. Open **Homebrew Channel → Settings → Add repository**.
2. Paste the URL for your variant:
   - Modern: `https://github.com/SikeXML/NieR-TV/releases/latest/download/webosbrew-modern.json`
   - Universal: `https://github.com/SikeXML/NieR-TV/releases/latest/download/webosbrew-universal.json`
3. Go back to the app list, open **Nier TV**, and press **Install**. New releases show up as updates automatically.

Rooted TV over SSH? This opens Homebrew Channel with the repository already filled in (swap `modern` for `universal` if needed):
```bash
luna-send -n 1 luna://com.webos.applicationManager/launch '{"id":"org.webosbrew.hbchannel","params":{"launchMode":"addRepository","url":"https://github.com/SikeXML/NieR-TV/releases/latest/download/webosbrew-modern.json"}}'
```

#### Option B — webOS Dev Manager (no root)
1. Install **Developer Mode** from the LG Content Store and enable Dev Mode + Key Server.
2. Download the `.ipk` for your variant from [Releases](https://github.com/SikeXML/NieR-TV/releases/latest).
3. In [webOS Dev Manager](https://github.com/webosbrew/dev-manager-desktop), connect to the TV, click **Install**, and pick the `.ipk`.

#### Option C — Command line
```bash
# Dev Mode (webOS CLI)
ares-install -d <TV_NAME> tv.niertv.app_<ver>_modern_arm.ipk

# Rooted TV (SSH)
scp tv.niertv.app_<ver>_modern_arm.ipk root@<TV_IP>:/tmp/nier.ipk
ssh root@<TV_IP> "luna-send -i luna://com.webos.appInstallService/dev/install '{\"id\":\"tv.niertv.app\",\"ipkUrl\":\"/tmp/nier.ipk\",\"subscribe\":true}'"
```

#### Reporting a problem
- **The app opens but something is wrong:** Settings → **Share Logs**, then paste the link it shows into an [issue](https://github.com/SikeXML/NieR-TV/issues).
- **The app won't open:** if your TV is missing something the app needs, a message appears on the TV with a report link. Paste that link into an [issue](https://github.com/SikeXML/NieR-TV/issues). Without internet, the same report is saved as `startup.log` next to `nier.log`.

Please add your TV model, webOS version and which IPK you installed (modern or universal). Log files, for Dev Mode / rooted TVs:
- `/media/developer/apps/usr/palm/data/tv.niertv.app/nier.log` and `startup.log`, or
- `/tmp/tv.niertv.app.log`

### Windows 10 / 11 (Portable x64)
1. Download `NierTV_<ver>_windows_x64.zip` from the [latest release](https://github.com/SikeXML/NieR-TV/releases/latest) and extract it anywhere (no installer needed).
2. Run `nier-tv.exe` (optionally create an empty `portable.txt` next to `nier-tv.exe` to store data locally instead of `%APPDATA%\NierTV`).
3. Controls:
   - `Arrows` / `WASD` / Mouse / XInput Gamepad — navigate
   - `Enter` / `Space` / Click — select (**Hold OK** on a title or episode for the Streams Drawer)
   - `Esc` / `Backspace` / Right-Click — back
   - `F` / `F11` / `Alt+Enter` — borderless fullscreen
   - `M` — mute toggle

### Android TV / Google TV / Phones & Tablets
One APK covers phones, tablets, and Android TV / Google TV (arm64 and 32-bit ARM devices).

- **Phone / tablet:** open the [latest release](https://github.com/SikeXML/NieR-TV/releases/latest) on the device, download `NierTV_<ver>_android_universal.apk`, open it, and allow "Install unknown apps" when asked.
- **Android TV / Google TV:** install **Downloader** (by AFTVnews) from the Play Store, enter the release page URL, download the APK, and install it. Or from a computer:
  ```bash
  adb connect <TV_IP>
  adb install -r NierTV_<ver>_android_universal.apk
  ```

---

## Workspace Layout

```text
crates/
├── nier-platform/   # Unified GL (GLES2 + Desktop 3.3 Core), InputEvent, VideoBackend, PlatformEnv
├── nier-core/       # Stremio API, addons, library sync, streams, subtitles, multi-source skip, anime, other_shows
├── nier-gfx/        # Batched 2D GL renderer, cosmic-text RTL engine, tiered Card/Hero GPU cache, QR
├── nier-app/        # Cross-platform App state, UI primitives, pointer/touch hit-testing, 11 screens
├── nier-p2p/        # Pure-Rust on-demand stream-to-HTTP Range helper (library + isolated binary)
├── nier-webos/      # LG webOS SDL2 + GLES2 + Luna media pipeline
├── nier-windows/    # Native Win32 + WGL OpenGL 3.3 Core + dynamic libmpv + XInput gamepad
└── nier-android/    # Android JNI cdylib + Media3 ExoPlayer bridge + in-process streaming helper
android/             # Thin Kotlin Android TV (Leanback) + Mobile host app
```

---

## Building from Source (Linux / WSL)

### Unit Tests
```bash
cargo test --workspace --locked
```

### LG webOS IPKs (Pure Zig — No Buildroot SDK Needed)
Requires Rust target `armv7-unknown-linux-gnueabi` and `zig`:
```bash
bash tools/build-webos.sh modern
bash tools/build-webos.sh universal
```

### Windows x64 Portable Zip
Requires Rust target `x86_64-pc-windows-gnu`, `zig`, and `7z`/`bsdtar`:
```bash
bash tools/fetch-libmpv.sh
bash tools/build-windows.sh
```

### Universal Android APK (`arm64-v8a` + `armeabi-v7a`)
Requires Rust targets `aarch64-linux-android` & `armv7-linux-androideabi`, JDK 17, and Android SDK/NDK r27:
```bash
bash tools/setup-android-sdk.sh
bash tools/build-android.sh
```

---

## License

Licensed under the [GNU General Public License v3.0](LICENSE).
Bundled open-source fonts (`assets/fonts/`) are distributed under the SIL Open Font License 1.1.
