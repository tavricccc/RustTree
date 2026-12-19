<p align="center">
  <img src="docs/icon.png" alt="" width="96">
</p>

<h1 align="center">RustTree</h1>

<p align="center"><b>See what is filling up your drive, and clear it out.</b></p>

<p align="center">
  <a href="../../releases/latest">Download</a> ·
  <a href="#what-you-can-do">Features</a> ·
  <a href="#questions">Questions</a>
  <br>
  <strong>English</strong> · <a href="README.zh-TW.md">繁體中文</a>
</p>

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/screenshot-dark.png">
    <img src="docs/screenshot.png" alt="RustTree showing a user folder: folders sorted by size at the top, and a map below where every file is a tile as large as the space it takes" width="820">
  </picture>
</p>

Your drive is full, and Windows won't say why. RustTree scans it in seconds and draws everything on it to scale, so the forgotten disk image and the 4 GB backup are the first things you see.

On the PC it was made on, a drive with 1.5 million files takes about 5 seconds.

## Get started

1. [Download the installer](../../releases/latest) and run it. You need 64-bit Windows 10 or 11.
2. SmartScreen may warn you, because RustTree isn't code-signed yet. Click **More info**, then **Run anyway**.
3. Open RustTree, pick a drive and click **Scan**.

Only curious about one folder? Right-click it in File Explorer and choose **Analyze with RustTree**.

## What you can do

### Find the big things

- **See it to scale.** Bigger tile, bigger file. The colors tell videos, archives, programs and documents apart.
- **Go straight in.** Pick a folder in the list and the map follows. Paste a path to jump to it.
- **List the largest files,** wherever they are hiding.
- **Narrow it down.** Search by name, size, type, or how long a file has been left alone.

### Clear them out

<p align="center">
  <img src="docs/cleanup.png" alt="The Cleanup view, listing temporary files, caches and build output with their sizes" width="820">
</p>

- **Start with the easy ones.** Cleanup gathers temporary files, browser caches, crash reports and leftovers from coding projects: things you can do without, or get back by downloading or building again.
- **Change your mind.** Everything goes to the Recycle Bin, and RustTree asks first.
- **Leave Windows alone.** Items the system needs can't be deleted from RustTree.

### Make it yours

Light or dark, in English or Traditional Chinese. RustTree remembers how you left it.

## Your data stays yours

RustTree has no account, no ads and no telemetry, and it never goes online. Your file names stay on your PC.

## Questions

**Why does it ask for administrator rights?**
They let RustTree read the drive's own index instead of opening every folder, which is faster and more accurate. You can say no: it still works, and a small warning sign in the corner lets you switch later.

**I deleted files. Why is my drive still full?**
They are in the Recycle Bin. Empty it to get the space back.

**Why is the total higher than what Windows shows?**
Windows keeps some files in several places at once. Without administrator rights, RustTree counts each of them.

## Build it yourself

You need [Rust](https://rustup.rs).

```sh
cargo run --release -p rusttree-app
```

To make the installer, get [NSIS](https://nsis.sourceforge.io) and run `packaging/build-installer.ps1` in PowerShell 7.

## License

[Apache 2.0](LICENSE)
