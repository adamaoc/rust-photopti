# Rust-Photopti

Resizes and compresses batches of photos on a Mac.

This is an experiment: a Rust remake of [Photopti](https://github.com/adamaoc/photopti-app), which is
written in JavaScript with Electron. It has the same features and a new design, and takes 8 MB on disk.
Photopti is the one with a ready-made download. This one you build yourself.

[People Keep Rewriting Apps in Rust, So I Tried It](https://adamaoc.com/field-notes/rebuilt-photopti-in-rust)
tells how it went. The timings in it are from before Photopti's speed update in December 2026.

![A finished batch](docs/batch.png)

Drop in photos or folders. Smaller copies go in a new `Opti` folder beside them. The originals are
never changed, and no existing file is overwritten.

- Open photos from Finder with Open With, or drop photos and folders on the Dock icon
- Resize to a width or by percent
- Write JPEG, WebP or AVIF
- Read JPEG, PNG, WebP, AVIF, HEIC, TIFF, GIF and BMP
- Keep or remove photo details such as camera, date and location
- Rename a batch to `name-001`, `name-002` and so on
- Crop one photo into an extra cover image

![Cropping the cover](docs/cover.png)

## Build it

Needs macOS 13 or later, Xcode's command line tools and [rustup](https://rustup.rs). The right Rust
version installs itself. It does not run on Windows or Linux, because macOS opens the photos.

```bash
scripts/bundle
```

This makes `dist/Rust-Photopti.app`. Drag it to Applications. It is signed for this Mac only.

For development, `cargo run` starts the app and `cargo test` runs the tests. `AGENTS.md` shows where
everything is.

## License

[MIT](LICENSE)
