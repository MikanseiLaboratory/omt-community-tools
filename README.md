<picture>
  <source media="(prefers-color-scheme: dark)" srcset="assets/branding/omt-community-tools-logo-on-dark.svg">
  <img alt="OMT Community Tools" src="assets/branding/omt-community-tools-logo-on-light.svg" width="720">
</picture>

# OMT Community Tools

Open Media Transport production utilities for Windows, macOS, and Linux. This is an independent community project and is not affiliated with StudioCoast Pty Ltd or vMix.

[![CI](https://github.com/MikanseiLaboratory/omt-community-tools/actions/workflows/ci.yml/badge.svg)](https://github.com/MikanseiLaboratory/omt-community-tools/actions/workflows/ci.yml)
[![Latest release](https://img.shields.io/github/v/release/MikanseiLaboratory/omt-community-tools?label=Latest%20release)](https://github.com/MikanseiLaboratory/omt-community-tools/releases/latest)

<img src="assets/screenshots/studio-monitor.png" alt="Studio Monitor" width="900">

## Download

**[Download the latest release](https://github.com/MikanseiLaboratory/omt-community-tools/releases/latest)**

Windows `.msi` / `-setup.exe` · macOS `.dmg` · Linux `.deb` / `.AppImage`

## Tools

| Tool | Description |
|------|-------------|
| Studio Monitor | Discover and view OMT sources. Press `F9` to send a clean feed to a second display. |
| Multiviewer | Arrange multiple OMT sources in an editable mosaic and keep their decoded pictures on the GPU. |
| Test Patterns | Send SMPTE-style patterns and tone over OMT. |
| Config Manager | View and edit the global OMT `settings.xml`. |
| Discovery Server | GUI + CLI TCP discovery server (port 6399). |

## Quick start

1. Install and open **OMT Tools**.
2. **Studio Monitor** — pick a source from the list. `F9` opens a clean feed (video only) on another display; configure the display, cursor, and overlays in **Preferences → Clean feed output**.
3. **Multiviewer** — add discovered sources or an `omt://` URL, then drag sources onto tiles or use **Assign**. Every tile is fixed at 16:9 and the mosaic is centered in the canvas. Pick a preset from **Layout**, select a tile and use **Split into 4**. Select four tiles in a 2×2 block (Shift-click or Cmd/Ctrl-click) and use **Merge** to combine them into one; you can also right-click a tile. `F11` toggles fullscreen and `Esc` leaves fullscreen or a focused tile.
4. **Test Patterns** — choose a pattern and press **Start** to publish a test source.
5. **Config Manager / Discovery Server** — open them from the launcher.

Multiviewer requests the source's reduced-bandwidth Preview stream by default. Decoded video textures stay on the renderer's wgpu device and are sampled directly by the panes; the CPU is used for layout, labels and audio peak meters, not for copying video pixels. Audio is metered only and is not played.

## Core technology

- **OMT (Open Media Transport)** over the LAN with mDNS discovery
- Native **Rust** tools built with **egui/eframe** + **wgpu**, with VMX and SIMD
- **Tauri** launcher with Windows / macOS / Linux builds

> **First launch:** macOS/Windows may show a first-launch security prompt; Linux needs Avahi for discovery and a Vulkan driver.

## Testing

Run the workspace tests, including the property-based Multiviewer layout tests, with:

```sh
cargo test -p multiviewer-core -p omt-multiviewer -p omt-media
```

The Multiviewer also has `cargo-fuzz` targets for arbitrary configuration bytes and layout operation sequences. See [fuzz/README.md](fuzz/README.md) for commands and corpus handling.

## License

[PolyForm Shield 1.0.0](LICENSE) — source-available; see the license for terms.
