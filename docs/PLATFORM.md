# Cross-platform plan

Stage 1 audit + fixes, 2026-12-17 (Erin: keep trucking).
Linux is the proven platform; macOS/Windows are **not
claimed** until CI builds them and a human runs them.

## Fixed in stage 1

- `crates/rustide-core/src/platform.rs` — one seam for
  OS conventions, unit-tested for all three OSes on any
  host: browser opener (`xdg-open` / `open` /
  `cmd /C start ""`), home dir (`$HOME` /
  `%USERPROFILE%`), config dir (XDG / `~/Library/
  Application Support` / `%APPDATA%`), exe suffix.
- Settings path, Online Help, Properties URL-open,
  wizard/demo/clone home paths, rust-analyzer search
  all go through it.
- Generated programs' `open_url` helper is cfg'd per OS.
- libcosmic features: `wayland`/`x11`/`xdg-portal` only
  on Linux (`cfg(target_os = "linux")` dependency);
  macOS/Windows get `wgpu`/`tokio`/`multi-window`.
- Already portable before this stage: process runner
  kill (`cfg(unix)` process-group SIGTERM, plain kill
  elsewhere), profiler (gdb/PTY `cfg(unix)`, honest
  not-available stub elsewhere), file dialogs
  (libcosmic file chooser), Tok Mono (generated TTF).

## Known Linux-only / blockers

- **libcosmic itself**: COSMIC's toolkit; whether the
  pinned rev builds and runs on macOS/Windows is
  unproven. This is the big unknown — CI answers the
  build half, only a real machine answers the run half.
- **Packaging** (`package.rs`): .desktop/AppStream/dpkg
  .deb — Linux by design. Windows (zip/MSIX) and macOS
  (.app bundle) packaging are later stages.
- **GTK/Qt generated projects**: need GTK 4 / Qt 6 dev
  libraries per OS; templates assume Linux package
  names in their READMEs.
- **Debug/profile**: gdb DAP + PTY profiler are
  Unix-shaped; Windows would want a different debugger
  story. Honest stubs, not silent failures.
- **Terminal**: output capture is portable; there is no
  embedded PTY terminal yet on any OS.
- **Window position restore**: Wayland compositors
  ignore client placement (size/maximized stick);
  Windows/macOS placement is untested.
- **Paths in tests/docs**: some fixtures use `/tmp`,
  `/home/...` strings — test data only, not runtime
  assumptions. Runtime temp paths use
  `std::env::temp_dir()`.

## Proof route

`.github/workflows/platforms.yml` (in tree): cargo
check + core tests on ubuntu/macos/windows runners.
**Snapshot pushes cannot land workflow files** — this
file needs a push from Joel's box or the GitHub web UI
before it runs. Until it is green there, macOS/Windows
support is a plan, not a claim.

Stage 2 (after CI speaks): fix whatever libcosmic/
winit surfaces, per-OS packaging, debugger story.
