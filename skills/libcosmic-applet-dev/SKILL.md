---
name: libcosmic-applet-dev
description: Scaffold and build native COSMIC Desktop Wayland panel applets using libcosmic and cosmic-applet-template.
---

# COSMIC Panel Applet Development Guide

COSMIC panel applets are independent Wayland client binaries built with `libcosmic` following the MVU (Model-View-Update) architecture.

## Guidelines

1. **Keep applets thin:** Keep shared schemas, IPC contracts, and provider logic in `space-tether-common` and heavy workflows in `space-tether-app` or `space-tether-core`.
2. **Use `cosmic-config` live subscriptions:** Subscribe to `~/.config/cosmic/io.github.jemraider21.SpaceTether/v1/` updates so changes made in the CLI or desktop hub apply immediately without restarting the panel.
3. **AppStream & Packaging:**
   - Desktop hubs declare `com.system76.CosmicApplication` (eligible for Flathub).
   - Panel applets declare `com.system76.CosmicApplet` (for the COSMIC Flatpak repository).
   - Avoid using `"COSMIC"` in third-party app names or `com.system76.*` App IDs.
4. **Scaffolding:** Use `cosmic-applet-template` with `cargo generate` or mirror the crate structure in `crates/space-tether-applet/`.
