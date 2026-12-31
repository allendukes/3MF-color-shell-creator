# Color Shell

Drop a Bambu Studio or OrcaSlicer `.3mf` project on the window. The app saves a
copy with `mmu_segmented_region_max_width` set, so painted colors stay in a thin
outer shell. Your original is never changed.

After converting, open the copy, click **Slice**, and check the preview.

## Build on your own computer

Install Rust from https://rustup.rs (1.95 or newer), then run this in the folder:

- **Mac:** `./build-mac.sh` (makes `dist/Color Shell.app`)
- **Windows:** `cargo build --release` (makes `target\release\color-shell.exe`).
  The Rust installer will offer to install the Visual Studio C++ build tools,
  which are required.

To try it without packaging, use `cargo run --release`.

## Build both with GitHub

Push this folder to a GitHub repository. The **Build** workflow makes both apps.
Open the finished run under **Actions** and download them from **Artifacts**.

The apps aren't signed with a paid developer certificate, so a downloaded copy
gets a warning the first time you open it:

- **Mac:** try to open it, then go to System Settings > Privacy & Security and
  click **Open Anyway**.
- **Windows:** click **More info**, then **Run anyway**.

## Code

- `src/convert.rs`: the `.3mf` edit, with tests
- `src/main.rs`: the window

## Thanks to the following:
**Original Video Inspiration**: https://www.tiktok.com/@doomtools/video/7725511864427253005?_r=1&_t=ZP-9ChAE6kLvgN
**Claude**