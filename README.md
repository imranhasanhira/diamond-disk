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
    <a href="#features">Features</a> ·
    <a href="#how-it-compares">Compare</a> ·
    <a href="#download">Download</a> ·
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
  <b>&lt; 2 sec</b> 1 TB NVMe scan
  · <b>~150 MB</b> RAM for 5M files
  · <b>~2–7 MB</b> native binary
  · <b>0 bytes</b> telemetry / network
</p>

## What you get

Pick a volume or drop a folder, press the circular Scan button, and browse allocated space.
The Home screen keeps disks on the left and the Scan action on the right.
Scan as Administrator is a separate checkbox; double-clicking a drive still starts a normal scan.
The analysis window keeps one tab bar, one View menu, and a Trash Queue for staged deletes.
Sunburst is the default map. Treemap, Circle Packing, and Icicle use the same scan tree.
Search, File Inspector, and Preferences use the same shortcuts on every platform, with Ctrl in place of Cmd.
Marked items stay in the Trash Queue until you move them to Trash or confirm a permanent delete.
The scanner never follows directory symlinks, so loops and junctions stay out of the tree.

## Requirements

- macOS 13 or later
- Windows 10/11 x64
- Linux x86_64 with OpenGL, X11 or Wayland

The scanner reads file metadata. It does not upload names, sizes, or paths.
Release builds ship a macOS Universal disk image, two Windows zips, and Linux AppImage, deb, and rpm packages.
Each frontend keeps the same Home split, circular Scan button, four maps, and Trash Queue.
Source lives in `scanner-core/` plus `mac-app/`, `windows-app/`, and `linux-app/`.
Closing a scan tab drops that scan's arena and returns pages to the OS.
Hidden Space is the gap between volume used bytes and scanned allocated bytes.

## Features

| | |
| :--- | :--- |
| **Kernel-speed Rust core** | `getattrlistbulk` on macOS, raw `$MFT` on Windows, `getdents64` on Linux. |
| **Four maps + live scan** | Sunburst, Treemap, Circle Packing, and Icicle, with a live map while the scan runs. |
| **Tabs and rescans** | Pinned Home tab, independent scan tabs, and a folder rescan that does not freeze the window. |
| **Zero-hitch explorer** | Tree, List, and Icon with a pinned size column and middle-truncated names. |
| **Safe Trash Queue** | Stage items, then Move to Trash / Recycle Bin, or confirm a permanent delete. |
| **Private by default** | Metadata only. CI fails if a build links a network library. |

## How it compares

Existing analyzers already do this job well. The table records platform and feature facts, not rankings.

| | DiamondDisk | DaisyDisk | WizTree | GrandPerspective | Baobab / QDirStat | ncdu |
| :--- | :--- | :--- | :--- | :--- | :--- | :--- |
| Platforms | macOS, Windows, Linux | macOS | Windows | macOS | Linux | Unix |
| License | MIT | Paid | Free / paid | Free / paid | Free | Free |
| Fast path | Per-OS kernel APIs | macOS APIs | NTFS `$MFT` | Standard walk | Standard walk | Standard walk |
| Maps | 4 | Sunburst | Treemap | Treemap | 1–2 | List |
| Live map | Yes | Progress only | Progress only | No | No | Counters |
| Offline | Yes | Local + optional cloud | Local | Yes | Yes | Yes |

## Download

| Platform | File |
| :--- | :--- |
| macOS Universal | [DiamondDisk-macOS-universal.dmg](https://github.com/imranhasanhira/diamond-disk/releases/latest/download/DiamondDisk-macOS-universal.dmg) |
| Windows standard (~4–8 MB) | [DiamondDisk-win-x64-framework-dependent.zip](https://github.com/imranhasanhira/diamond-disk/releases/latest/download/DiamondDisk-win-x64-framework-dependent.zip) |
| Windows standalone (~60–85 MB) | [DiamondDisk-win-x64-self-contained.zip](https://github.com/imranhasanhira/diamond-disk/releases/latest/download/DiamondDisk-win-x64-self-contained.zip) |
| Linux AppImage | [DiamondDisk-linux-x86_64.AppImage](https://github.com/imranhasanhira/diamond-disk/releases/latest/download/DiamondDisk-linux-x86_64.AppImage) |
| Linux deb | [DiamondDisk-linux-x86_64.deb](https://github.com/imranhasanhira/diamond-disk/releases/latest/download/DiamondDisk-linux-x86_64.deb) |
| Linux rpm | [DiamondDisk-linux-x86_64.rpm](https://github.com/imranhasanhira/diamond-disk/releases/latest/download/DiamondDisk-linux-x86_64.rpm) |

<details>
<summary>Installation &amp; First-Launch Notes (Gatekeeper / SmartScreen / AppImage)</summary>

- **macOS:** unsigned builds need Right-click → Open the first time. Grant Full Disk Access for a complete volume scan.
- **Windows:** SmartScreen may warn on unsigned zips. The standard zip needs .NET 8 and the Windows App Runtime; the standalone zip does not.
- **Linux:** `chmod +x DiamondDisk-linux-x86_64.AppImage` then run it. `.deb` / `.rpm` install `diamonddisk` on PATH.

</details>

<details>
<summary>Build from Source (3 Commands)</summary>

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
bash scripts/package-linux.sh 0.1.8
```

</details>

<p align="center">MIT · <a href="CONTRIBUTING.md">Contributing</a> · <a href="docs/RELEASING.md">Releasing</a></p>
