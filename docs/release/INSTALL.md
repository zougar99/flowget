# Install

Two ways: the installers from a release, or a build from source.

## From a release (no toolchain)

Every file below is produced by CI from the tag, on the platform it ships for.
Nothing is uploaded from a laptop.

**Latest:** <https://github.com/zougar99/flowget/releases/latest>

### Windows 10 / 11 (x64)

| File | What it is |
|---|---|
| `FlowGet_<version>_x64-setup.exe` | the NSIS setup — recommended; installs per user, writes the *Apps & features* entry |
| `FlowGet_<version>_x64_en-US.msi` | an MSI, for a machine managed by policy |
| `FlowGet-<version>-portable.exe` | no install, no admin: download and double-click |

The installers are not code-signed, so SmartScreen shows *"Windows protected your
PC"* on first run: **More info → Run anyway**. WebView2 (the rendering engine) is
part of Windows 10/11 and is not downloaded.

### Linux (x86_64)

```bash
sudo apt install ./FlowGet_<version>_amd64.deb
# or
chmod +x FlowGet_<version>_amd64.AppImage && ./FlowGet_<version>_amd64.AppImage
# or the bare binary
chmod +x FlowGet-<version>-linux-x86_64 && ./FlowGet-<version>-linux-x86_64
```

Needs WebKitGTK 4.1 (`libwebkit2gtk-4.1-0`) — present on current desktops; the
`.deb` pulls what it needs.

### Check the file before running it

Each release page lists a `SHA256SUMS` for every asset:

```bash
sha256sum -c SHA256SUMS --ignore-missing
# Windows PowerShell
Get-FileHash .\FlowGet_0.8.0_x64-setup.exe -Algorithm SHA256
```

A hash that does not match the release page means the file did not arrive intact
or did not come from here. Do not run it.

## From source

```bash
git clone https://github.com/zougar99/flowget.git
cd flowget/app
npm ci
npm run tauri build -- --bundles nsis      # Windows
# or, to run it without packaging
npm run tauri dev
```

The Rust toolchain (stable), Node 22, and — on Linux — the platform libraries
`libwebkit2gtk-4.1-dev libgtk-3-dev librsvg2-dev libsoup-3.0-dev
libayatana-appindicator3-dev patchelf` are needed.

The release workflow does exactly these steps on Windows and Ubuntu; if a step
here fails, the workflow's log for the same step is the place to compare.

## What is in a release

The tag `vX.Y.Z` must equal `app/package.json` — the `version` job fails the run
otherwise, so a release cannot advertise a number the program does not have.
The four files a version is written in:

```
app/package.json
app/src-tauri/Cargo.toml
app/src-tauri/tauri.conf.json
app/rules/Cargo.toml
```

## Where the old program went

Releases up to **v0.7.2** ship the egui program (`FlowGet-Setup.exe` and
`flowget-portable-<version>.zip`). From **v0.8.0** the release carries the
desktop app instead. The old workflow still exists, on the `legacy-v*` tag
prefix, so an old artefact can be rebuilt without colliding with a new one.
