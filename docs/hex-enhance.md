# Hex Enhance (Windows fork)

Hex Enhance is the Windows identity of this fork, so it can be installed and
updated beside the official Hex 3.9.1 installation without sharing binaries,
settings, history, models, logs, or the singleton lock.

## Separate identity

| Item | Official Hex | Hex Enhance |
| --- | --- | --- |
| Window, tray, and product name | Hex | Hex Enhance |
| Installed executable | `hex.exe` | `hex-enhance.exe` |
| Roaming data | `%APPDATA%\hex` | `%APPDATA%\hex-enhance` |
| Local data | `%LOCALAPPDATA%\hex` | `%LOCALAPPDATA%\hex-enhance` |
| Config folder | `%USERPROFILE%\.config\hex` | `%USERPROFILE%\.config\hex-enhance` |
| Instance event | `Local\anomaly.hex.app` | `Local\xenstar.hex-enhance.app` |
| Startup value | `Hex` | `Hex Enhance` |
| Start Menu shortcut | `Hex.lnk` | `Hex Enhance.lnk` |
| Uninstall key | vendor installer key | `HKCU\...\Uninstall\HexEnhance` |

All of that is centralized in `src/brand.rs` and `src/app_paths.rs`.

Hex Enhance has no upstream update channel. On Windows, `src/updater.rs`
reports it as a source build, so it never downloads or replaces itself with
Anomaly's release. Update the fork explicitly by merging upstream `dev`,
running the checks, rebuilding, and rerunning the installer.

Some user-facing content stays intentionally shared with upstream Hex:

- default screenshots still go to `Pictures\Hex`
- Annotate's built-in capture path still uses the Scrawl folder
- fresh settings start with the same shortcuts, so configure different
  shortcuts in Hex Enhance before enabling both listeners

## Build and install on Windows x64

Install Hex's normal Windows prerequisites from `scripts/setup-windows.ps1`.
For a GPU-enabled build, the Vulkan SDK and SPIRV-Headers must be available.
Visual Studio 2019 needs CMake's Ninja generator for ggml's shader dependency
rules; current Visual Studio releases can use their normal generator.

Build a release and stamp a fork version:

```powershell
# Only needed for a portable SDK / Visual Studio 2019 Build Tools:
# $env:VULKAN_SDK = 'E:\AI-WORK\Tools\VulkanSDK\1.4.370.0'
# $env:CMAKE_GENERATOR = 'Ninja'
$env:HEX_VERSION = "3.9.1-enhance.2"
$env:TRANSCRIBE_CMAKE_ARGS = "-DGGML_NATIVE=OFF"
cargo build --locked --release --bin hex
```

Install it away from the official Hex directory:

```powershell
.\scripts\install-windows-enhance.ps1 `
  -Executable .\target\release\hex.exe `
  -InstallDir "$env:LOCALAPPDATA\Programs\Hex Enhance" `
  -Version "3.9.1-enhance.2"
```

The installer refuses the official Hex directory, writes only
`hex-enhance.exe`, notices, and its own uninstaller under `-InstallDir`,
creates `Hex Enhance.lnk`, and does not add anything to `PATH`.

`scripts/uninstall-windows-enhance.ps1` removes the app, shortcut, startup
value, and uninstall entry. It keeps settings and models unless `-DeleteData`
is passed. It refuses the official Hex folder and source checkouts, so only
run the copy installed beside `hex-enhance.exe`.

## Updating from upstream

1. Fetch upstream `dev` and merge or rebase it into this fork.
2. Resolve identity changes centrally in `src/brand.rs` and `src/app_paths.rs`.
3. Run formatting, clippy, the full binary tests, and a release build.
4. Run `scripts/install-windows-enhance.ps1` again with an incremented fork
   version.

The fork's installer and runtime never write to the official Hex installation
or its data folders.

## Download for another Windows PC

A ready Windows x64 zip is published on this fork's GitHub Releases:
https://github.com/xenstar/hex/releases

Download `HexEnhance-3.9.1-enhance.2-windows-x64.zip`, extract it, and run
`Install Hex Enhance.cmd`. That installs `hex-enhance.exe` under
`%LOCALAPPDATA%\Programs\Hex Enhance` and adds a Start Menu shortcut. The
build is unsigned, so Windows SmartScreen may ask before the first launch.

## Cloud dictation for a friend

Hex Enhance can dictate through OpenRouter MAI-Transcribe 2.5 or Bailian /
DashScope China. OpenRouter requests now send the language hint and MAI
`keyterms[]` from Vocabulary. A China user can pick **Bailian / DashScope**,
paste one Bailian API key, and dictate: speech uses Qwen WSS in China, and
cleanup reuses that key with `qwen3.8-flash`. If the console shows a workspace
API Host, paste it into Advanced › base URL so speech and cleanup use that
China workspace. See [`remote-dictation.md`](remote-dictation.md) and
[`byok-cleanup.md`](byok-cleanup.md).
