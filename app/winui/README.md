# FlowGet for Windows (WinUI 3)

The Windows shell is a native C# / WinUI 3 desktop application. The existing Rust transfer engine is launched as a private child process and communicates over newline-delimited JSON on redirected stdin/stdout; it does not start a localhost server. Download rows and settings are saved in the current user's local application state folder (`%LOCALAPPDATA%\FlowGet\state.json` on Windows). If the app closes during a transfer, that row reopens as paused and can resume from the engine's partial-download metadata.

## Build and create a Windows installer

Build on Windows 10/11 x64 with the .NET 8 SDK, Rust stable with the MSVC toolchain, and Inno Setup 6 installed and available as `iscc.exe` on `PATH`:

```powershell
./app/winui/Build-Windows.ps1
```

The script compiles `flowget-backend.exe`, publishes a self-contained WinUI app, verifies that both executables are present, then creates `app/winui/artifacts/FlowGet-Setup.exe`. The script stops with a clear prerequisite error rather than reporting success without an installer.

Generated binaries and installer output belong in `app/winui/artifacts/` and are not checked into Git.

## Current verification status

The WinUI project and packaging scripts are source-only in this checkout. A successful Windows build and installation test are required before claiming that a releasable installer has been validated.
