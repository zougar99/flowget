# FlowGet native Rust application

The desktop application lives at the repository root: `src/main.rs`, `src/app.rs`
and `src/app/` implement its native egui interface, and `engine/` and `domain/`
provide its Rust download engine and data model. The native application does not
use C#, a web frontend or a WebView.

On Windows, with Rust, 7-Zip and Inno Setup 6 installed, build the executable and installer. The build downloads a pinned, checksum-verified Mesa package from GitHub for application-local OpenGL rendering:

```powershell
./app/native/Build-Windows.ps1
```

The installer is `app/native/artifacts/FlowGet-Setup.exe`. Windows build, launch,
and installation still need verification. The current native entry point opens no
localhost listener; the legacy CLI and browser integration are disabled. The
`backend/` and `rules/` crates are an independent experimental implementation,
not yet connected to the root application; their saved data is not migrated.
