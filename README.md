# OffDesk

[![CI](https://github.com/brouzb/OffDesk-Screensaver/actions/workflows/ci.yml/badge.svg)](https://github.com/brouzb/OffDesk-Screensaver/actions/workflows/ci.yml)
[![Release](https://img.shields.io/github/v/release/brouzb/OffDesk-Screensaver)](https://github.com/brouzb/OffDesk-Screensaver/releases/latest)
[![Platform](https://img.shields.io/badge/platform-Windows%2010%2F11%20x64-0078D6)](#install)
[![License: MIT](https://img.shields.io/badge/license-MIT-green.svg)](LICENSE)

A lightweight, GPU-accelerated Windows screensaver written in **Rust** (Win32 + Direct2D + DirectWrite) that tracks how long you've been away from your desk and generates an offline HTML activity report.

<p align="center">
  <img src="docs/images/screensaver-preview.jpg" alt="OffDesk Screensaver" width="100%" />
</p>

## Features

- **True Away-Time Tracking:** Syncs with Windows idle time (`GetLastInputInfo`) so the timer starts from your actual away time, not zero.
- **Live Clock & Date:** Shows away duration (`HH:MM:SS`), current time (`HH:MM:SS`), and date with smooth rolling digits and ambient lighting.
- **Burn-In Protection:** Periodic pixel drift on a pure black background for OLED/IPS displays.
- **Offline HTML Report:** Logs away sessions (`sessions.log`) and builds a standalone `report.html` with daily timelines, range/month filters, custom multi-day totals, dark/light modes, Print/PDF export, and an optional Desktop shortcut.
- **Single Binary:** Self-contained `OffDesk.scr` (~650 KB) with zero runtime dependencies.
- **Optional Persian / Jalali Calendar:** Toggleable in Settings or live inside the HTML report.

## Activity Report

<p align="center">
  <img src="docs/images/report-preview.jpg" alt="OffDesk Activity Report" width="100%" />
</p>

## Install

1. Download `OffDesk.scr` from [Releases](https://github.com/brouzb/OffDesk-Screensaver/releases/latest).
2. Right-click `OffDesk.scr` -> **Install** (or **Configure** to open Settings directly).
3. Click **Settings...** to adjust idle sync, exit rules, Desktop shortcut, or the report folder (default: `Documents\OffDesk Reports`).

## Build from Source

Requires Windows 10/11 (x64), Rust (`msvc`), and PowerShell.

```powershell
.\build-scr.ps1
```

Runs tests and `clippy`, then writes `dist\OffDesk.scr` with its SHA256 checksum.

```powershell
# Run fullscreen
& '.\dist\OffDesk.scr' /s

# Open settings
Start-Process '.\dist\OffDesk.scr' -Verb config
```

## License

[MIT](LICENSE) — Embedded font: [Vazirmatn](https://github.com/rastikerdar/vazirmatn) (OFL-1.1). · [فارسی](README.fa.md)