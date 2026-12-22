# Rust-Photopti

A native Mac app for resizing and compressing batches of photos, plus one cropped cover image per
batch. All Rust, no web view. It is a remake of Photopti (`adamaoc/photopti-app`, Electron) with
the same features and a new design. Mac only: macOS decodes the images.

## Commands

| Command | What it does |
|---------|--------------|
| `cargo run -- <files or folders>` | Starts the app with those photos added |
| `cargo test` | All tests, including ones that drive the whole window without showing it |
| `cargo clippy --all-targets` | Must print no warnings |
| `cargo fmt` | Formats the code |
| `scripts/bundle` | Builds `dist/Rust-Photopti.app` (about a minute) |
| `scripts/icon` | Rebuilds `assets/icon.icns` after editing `assets/icon.svg` |
| `cargo run --release --example convert -- <out> <jpeg\|webp\|avif> <width> <quality> <inputs>` | Runs a batch with no window, for timing and comparing |

## Layout

| Path | Holds |
|------|-------|
| `src/imaging/` | One image: decode, resize, encode, metadata. `unsafe` is only here, in `app/finder.rs` and in `memory.rs` |
| `src/batch/` | Many images: threads, output names, cancelling, the cover. `budget.rs` limits memory |
| `src/memory.rs` | The allocator. Gives large photo buffers straight back to macOS |
| `src/crop.rs` | Cover crop rules, in percentages of the photo |
| `src/app/session.rs` | What is loaded and chosen, and the rules about it. No drawing |
| `src/app/workers.rs` | Background threads. They report back with `Message` |
| `src/app/finder.rs` | Receives files from Finder and the Dock |
| `src/app/colors.rs` | Tells macOS the window is sRGB. Without it photos look too vivid |
| `src/app/pictures.rs` | Thumbnails and photo sizes, loaded as they scroll into view |
| `src/ui/` | Drawing. Returns `Action`s and never does slow work |
| `src/ui/theme.rs` | Every colour, font and spacing value |

## Rules

- Never change an original, and never overwrite a file. Results are written under a free name.
- macOS reports success for damaged photos. `src/imaging/complete.rs` checks for files
  that were cut short. A new input format needs a check there and a line in `files_cut_short_are_errors`. Add its
  type to `assets/Info.plist` as well, or Finder will not offer the app for it.
- Every control needs a name for VoiceOver through `widget_info`. The window tests find controls by
  that name. Handle clicks even when the control is only drawn on hover.
- Settings live in `~/Library/Application Support/Rust-Photopti/settings.json`. A bad value resets
  only itself, so old files keep working.
- Never push to `main`. Work on a branch and open a pull request with tests passing.
