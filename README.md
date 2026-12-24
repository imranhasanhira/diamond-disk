<div align="center">
  <img src="resources/linux/diamonddisk.png" width="88" height="88" alt="DiamondDisk mark">
  <h1>DiamondDisk</h1>
  <p>Fast, low-memory, 100% offline disk analyzer for macOS, Windows, and Linux.</p>
  <p>
    <a href="https://github.com/imranhasanhira/diamond-disk/releases/latest"><img alt="Latest Release" src="https://img.shields.io/github/v/release/imranhasanhira/diamond-disk?style=flat-square"></a>
    <a href="https://github.com/imranhasanhira/diamond-disk/actions"><img alt="CI" src="https://img.shields.io/github/actions/workflow/status/imranhasanhira/diamond-disk/ci.yml?style=flat-square&label=CI"></a>
    <img alt="MIT License" src="https://img.shields.io/badge/license-MIT-blue?style=flat-square">
    <img alt="Platforms" src="https://img.shields.io/badge/platforms-macOS%20%7C%20Windows%20%7C%20Linux-lightgrey?style=flat-square">
    <img alt="100% Offline" src="https://img.shields.io/badge/network-offline-success?style=flat-square">
  </p>
  <p>
    <a href="#what-you-get">What you get</a> ·
    <a href="#screens">Screens</a> ·
    <a href="#features">Features</a> ·
    <a href="#download">Download</a> ·
    <a href="#architecture">Architecture</a> ·
    <a href="#build-from-source">Build</a>
  </p>
  <table>
    <tr>
      <td align="center"><a href="docs/media/home.png"><img src="docs/media/home.png" alt="Home screen with a 1 TB SSD and a 512 GB flash disk" width="100%"></a></td>
      <td align="center"><a href="docs/media/scan.png"><img src="docs/media/scan.png" alt="Scan in progress on a 742.6 GB sample disk" width="100%"></a></td>
      <td align="center"><a href="docs/media/sunburst.png"><img src="docs/media/sunburst.png" alt="Sunburst map of a 742.6 GB sample disk" width="100%"></a></td>
      <td align="center"><a href="docs/media/treemap.png"><img src="docs/media/treemap.png" alt="Treemap of studio folders on a 742.6 GB sample disk" width="100%"></a></td>
    </tr>
  </table>
</div>

<p align="center">
  <b>5.0 MB</b> macOS disk image
  · <b>3.8–4.2 MB</b> Linux packages
  · <b>10.4 MB</b> Windows zip
  · <b>0 bytes</b> telemetry
</p>

<p align="center">Download sizes from the <a href="https://github.com/imranhasanhira/diamond-disk/releases/tag/v0.1.8">v0.1.8</a> release.</p>

## What you get

DiamondDisk shows where disk space went.
You pick a drive or folder, scan it, and browse the result as maps and file lists.

- **Home.** Disks sit on the left. The circular Scan button sits on the right.
- **Scan.** Double-click a drive for a normal scan. Use Scan as Administrator when you need protected folders.
- **Maps.** Watch space fill in while the scan runs. Sunburst is the default view.
- **Cleanup.** Stage files in the Trash Queue. Move them to Trash, or confirm a permanent delete.
- **Privacy.** Scans stay on this computer. DiamondDisk reads names, sizes, and dates only.

## Requirements

- **macOS.** macOS 13 or later.
- **Windows.** Windows 10 or 11, x64.
- **Linux.** x86_64 with OpenGL, plus X11 or Wayland.
- **Windows standard zip.** Needs .NET 8 and the Windows App Runtime.
- **Windows standalone zip.** Runs with no extra runtime install.
- **macOS access.** Grant Full Disk Access for a complete volume scan.

## Features

These are the tools you use in the app.

- **Scan a drive or folder.** Choose a volume, drop a folder, or reopen a recent scan.
- **See space as maps.** Switch among Sunburst, Treemap, Circle Packing, and Icicle. macOS also has Bubble Physics.
- **Browse files.** Use Tree, List, or Icon view. Search by name. Open the File Inspector for one item.
- **Keep several scans open.** Home stays pinned. Each scan gets its own tab.
- **Rescan one folder.** Refresh a folder after you clean it. The window stays usable.
- **Review Hidden Space.** See the gap between used volume bytes and scanned allocated bytes.
- **Stage deletes.** Mark items, review the Trash Queue, then move them to Trash or the Recycle Bin.
- **Stay offline.** The app works with the network off. CI fails if a build links a network library.

macOS also includes a care suite:

- **Smart Scan.** One overview of reclaimable space, with shortcuts into cleanup and system screens.
- **Cleanup.** Review caches and logs in Safe, Review, and Permanent groups.
- **Large Files.** Filter by kind and size. Sort by largest or oldest.
- **Duplicates.** Group identical files. Keep one copy. Stage the rest.
- **Applications.** See installed apps by size. Find leftover files from removed apps.
- **Speed.** Turn login items on or off.
- **Protection.** Check built-in security settings.
- **Advisor.** Ask local questions such as what is safe to delete.

Windows and Linux currently ship the analyzer: Home, maps, explorer, search, and Trash Queue.

## How it compares

Existing analyzers already do this job well.
The table records platform and feature facts.

| | DiamondDisk | DaisyDisk | WizTree | GrandPerspective | Baobab / QDirStat | ncdu |
| :--- | :--- | :--- | :--- | :--- | :--- | :--- |
| Platforms | macOS, Windows, Linux | macOS | Windows | macOS | Linux | Unix |
| License | MIT | Paid | Free / paid | Free / paid | Free | Free |
| Scan | Native OS scan | macOS APIs | NTFS table | Folder walk | Folder walk | Folder walk |
| Maps | 4 | Sunburst | Treemap | Treemap | 1–2 | List |
| Live map | Yes | Progress only | Progress only | No | No | Counters |
| Offline | Yes | Local + optional cloud | Local | Yes | Yes | Yes |

## Download

| Platform | File | Size in v0.1.8 |
| :--- | :--- | :--- |
| macOS Universal | [DiamondDisk-macOS-universal.dmg](https://github.com/imranhasanhira/diamond-disk/releases/latest/download/DiamondDisk-macOS-universal.dmg) | 5.0 MB |
| Windows standard | [DiamondDisk-win-x64-framework-dependent.zip](https://github.com/imranhasanhira/diamond-disk/releases/latest/download/DiamondDisk-win-x64-framework-dependent.zip) | 10.4 MB |
| Windows standalone | [DiamondDisk-win-x64-self-contained.zip](https://github.com/imranhasanhira/diamond-disk/releases/latest/download/DiamondDisk-win-x64-self-contained.zip) | 61.5 MB |
| Linux AppImage | [DiamondDisk-linux-x86_64.AppImage](https://github.com/imranhasanhira/diamond-disk/releases/latest/download/DiamondDisk-linux-x86_64.AppImage) | 4.2 MB |
| Linux deb | [DiamondDisk-linux-x86_64.deb](https://github.com/imranhasanhira/diamond-disk/releases/latest/download/DiamondDisk-linux-x86_64.deb) | 3.8 MB |
| Linux rpm | [DiamondDisk-linux-x86_64.rpm](https://github.com/imranhasanhira/diamond-disk/releases/latest/download/DiamondDisk-linux-x86_64.rpm) | 3.9 MB |

Checksums are in [SHA256SUMS.txt](https://github.com/imranhasanhira/diamond-disk/releases/latest/download/SHA256SUMS.txt).

## Install

- **macOS.** Open the disk image and drag DiamondDisk to Applications. Unsigned builds need Right-click, then Open, the first time.
- **Windows.** Unzip the archive and run DiamondDisk. SmartScreen may warn on unsigned zips.
- **Linux AppImage.** Run `chmod +x DiamondDisk-linux-x86_64.AppImage`, then start the file.
- **Linux packages.** Install the `.deb` or `.rpm`. The `diamonddisk` command lands on PATH.

## Tech details

These notes are for people who want the engine facts.

- **Scan path.** macOS uses `getattrlistbulk`. Linux uses `getdents64`. Windows uses `FindFirstFileExW`, with a raw NTFS `$MFT` path when it can.
- **Fallback.** Volumes that reject the fast path fall back to a normal directory walk.
- **Tree.** Each file node is 24 bytes. Names live in a compact blocked store.
- **Memory.** Closing a scan tab drops that scan tree and returns pages to the OS.
- **Links.** Directory symlinks stay out of the tree, so loops and junctions stay out of the map.
- **Live view.** The map updates from a preview tree while the full scan continues.
- **Privacy check.** CI fails if a build links a network library or declares a network entitlement.

## Architecture

One Rust core scans every platform.
Each desktop app draws the same Home layout, maps, and Trash Queue.

```mermaid
flowchart TB
  subgraph apps [Desktop apps]
    mac["macOS: SwiftUI and AppKit"]
    win["Windows: WinUI 3"]
    linux["Linux: egui"]
  end

  core["scanner-core in Rust"]
  os["Operating system file APIs"]

  mac --> core
  win --> core
  linux --> core
  core --> os
```

A scan walks folders in parallel, builds one tree, then feeds every view from that tree.

```mermaid
flowchart LR
  pick["Pick a drive or folder"] --> walk["Parallel folder walk"]
  walk --> tree["Compact scan tree"]
  tree --> maps["Maps"]
  tree --> files["File browser"]
  maps --> queue["Trash Queue"]
  files --> queue
```

On macOS, care screens call the same core for cleanup, large files, duplicates, and app inventory.

```mermaid
flowchart TB
  ui["macOS care screens"] --> care["Care APIs in scanner-core"]
  care --> walk["Shared folder walker"]
  walk --> disk["Local disk"]
```

Source lives in `scanner-core/`, `mac-app/`, `windows-app/`, and `linux-app/`.

## Screens

These stills follow the app order.
They use generated sample disks and a generated home folder.
Click a still to open it in a new tab.

### Analyze

<table>
  <tr>
    <td align="center"><a href="docs/media/screen-home.png" target="_blank" rel="noopener noreferrer"><img src="docs/media/screen-home.png" alt="Home" width="200"></a><br><sub>Home</sub></td>
    <td align="center"><a href="docs/media/screen-scan.png" target="_blank" rel="noopener noreferrer"><img src="docs/media/screen-scan.png" alt="Scan" width="200"></a><br><sub>Scan</sub></td>
    <td align="center"><a href="docs/media/screen-sunburst.png" target="_blank" rel="noopener noreferrer"><img src="docs/media/screen-sunburst.png" alt="Sunburst" width="200"></a><br><sub>Sunburst</sub></td>
    <td align="center"><a href="docs/media/screen-treemap.png" target="_blank" rel="noopener noreferrer"><img src="docs/media/screen-treemap.png" alt="Treemap" width="200"></a><br><sub>Treemap</sub></td>
  </tr>
  <tr>
    <td align="center"><a href="docs/media/circle-packing.png" target="_blank" rel="noopener noreferrer"><img src="docs/media/circle-packing.png" alt="Circle Packing" width="200"></a><br><sub>Circle Packing</sub></td>
    <td align="center"><a href="docs/media/icicle.png" target="_blank" rel="noopener noreferrer"><img src="docs/media/icicle.png" alt="Icicle" width="200"></a><br><sub>Icicle</sub></td>
    <td align="center"><a href="docs/media/bubble-physics.png" target="_blank" rel="noopener noreferrer"><img src="docs/media/bubble-physics.png" alt="Bubble Physics" width="200"></a><br><sub>Bubble Physics</sub></td>
    <td align="center"><a href="docs/media/space-map.png" target="_blank" rel="noopener noreferrer"><img src="docs/media/space-map.png" alt="Space Map" width="200"></a><br><sub>Space Map</sub></td>
  </tr>
</table>

### Clean & Optimize

<table>
  <tr>
    <td align="center"><a href="docs/media/smart-scan.png" target="_blank" rel="noopener noreferrer"><img src="docs/media/smart-scan.png" alt="Smart Scan" width="200"></a><br><sub>Smart Scan</sub></td>
    <td align="center"><a href="docs/media/cleanup.png" target="_blank" rel="noopener noreferrer"><img src="docs/media/cleanup.png" alt="Cleanup" width="200"></a><br><sub>Cleanup</sub></td>
    <td align="center"><a href="docs/media/large-files.png" target="_blank" rel="noopener noreferrer"><img src="docs/media/large-files.png" alt="Large Files" width="200"></a><br><sub>Large Files</sub></td>
    <td align="center"><a href="docs/media/duplicates.png" target="_blank" rel="noopener noreferrer"><img src="docs/media/duplicates.png" alt="Duplicates" width="200"></a><br><sub>Duplicates</sub></td>
  </tr>
  <tr>
    <td align="center"><a href="docs/media/advisor.png" target="_blank" rel="noopener noreferrer"><img src="docs/media/advisor.png" alt="Advisor" width="200"></a><br><sub>Advisor</sub></td>
    <td></td>
    <td></td>
    <td></td>
  </tr>
</table>

### System

<table>
  <tr>
    <td align="center"><a href="docs/media/speed.png" target="_blank" rel="noopener noreferrer"><img src="docs/media/speed.png" alt="Speed" width="200"></a><br><sub>Speed</sub></td>
    <td align="center"><a href="docs/media/apps.png" target="_blank" rel="noopener noreferrer"><img src="docs/media/apps.png" alt="Applications" width="200"></a><br><sub>Applications</sub></td>
    <td align="center"><a href="docs/media/leftovers.png" target="_blank" rel="noopener noreferrer"><img src="docs/media/leftovers.png" alt="Leftovers" width="200"></a><br><sub>Leftovers</sub></td>
    <td align="center"><a href="docs/media/protection.png" target="_blank" rel="noopener noreferrer"><img src="docs/media/protection.png" alt="Protection" width="200"></a><br><sub>Protection</sub></td>
  </tr>
</table>

## Build from source

Install Rust on every platform.
macOS also needs the Xcode Command Line Tools.
Windows needs the .NET 8 SDK.
Linux needs the GUI development packages listed below.

**macOS**

```bash
cargo build --manifest-path scanner-core/Cargo.toml --lib
mkdir -p scanner-core/target/current && cp scanner-core/target/debug/libscanner_core.a scanner-core/target/current/
swift build --package-path mac-app
```

**Windows**

```bash
cargo build --manifest-path scanner-core/Cargo.toml --release
dotnet build windows-app/DiamondDisk/DiamondDisk.csproj -c Release -p:Platform=x64
dotnet test windows-app/DiamondDisk.Tests/DiamondDisk.Tests.csproj
```

**Linux**

```bash
sudo apt-get install -y libxkbcommon-dev libgl1-mesa-dev libwayland-dev libx11-dev
cargo build --release --manifest-path linux-app/Cargo.toml
bash scripts/package-linux.sh 0.1.10
```

<p align="center">MIT · <a href="CONTRIBUTING.md">Contributing</a> · <a href="docs/RELEASING.md">Releasing</a></p>
