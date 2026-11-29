# Space Tether

First-class AI coding agent workflows, Wayland panel applets, automated crash diagnosis, and multi-provider model management for **COSMIC Desktop**.

- **App ID:** `io.github.jemraider21.SpaceTether`
- **CLI Binary:** `tether`
- **Repository:** https://github.com/jemraider21/space-tether-gemini
- **Specification:** [Space Tether — Project Specification & Architecture.pdf](docs/Space%20Tether%20%E2%80%94%20Project%20Specification%20%26%20Architecture.pdf)

## Workspace Layout

```text
space-tether/
├── Cargo.toml                  # Workspace root
├── justfile                    # Build, test, lint, and native install recipes
├── docs/                       # Architecture & project specification
├── resources/                  # COSMIC .desktop entries & AppStream metainfo XML
├── crates/
│   ├── space-tether-common/    # Shared RON config, UsageSnapshot, IPC, Tool Registry, CommandRunner, SecretStore, Providers, Theme Sync
│   ├── space-tether-core/      # CLI binary (`tether`): launch, prompt, default, usage-sync, skills, watch-report, sync, discover, secret, config
│   ├── space-tether-applet/    # libcosmic panel applet: quota/usage popup, default-agent switcher, middle-click launch
│   ├── space-tether-app/       # libcosmic desktop hub: Overview, Agents & Setup, Skills & Theming, Crash & Watch, built-in Chat
│   ├── space-tether-watch/     # libcosmic panel applet: pulsing blocked-session badge over Unix socket
│   └── space-tether-crash/     # Headless systemd daemon: systemd-coredump watcher, D-Bus notifications, and COSMIC-to-TUI theme sync
├── skills/                     # Portable agent skills symlinked into Claude Code, Codex, and OpenCode
└── systemd/                    # systemd --user units for 15-minute usage polling and crash watching
```

## Quick Start

```bash
# Build all binaries and panel applets
cargo build --workspace

# Run unit tests & lints
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings

# Inspect discovered tools, terminals, local models, and hardware recommendations
cargo run --bin tether -- discover

# Launch the desktop hub (optionally jumping to a specific page)
cargo run --bin space-tether-app -- --page overview

# Install all binaries, .desktop entries, AppStream metainfo, skills, and systemd units natively
just install

# Enable 15-minute usage polling and headless coredump monitoring
systemctl --user daemon-reload
systemctl --user enable --now space-tether-usage.timer space-tether-crash.service
```

## Uninstalling

First, remove **Space Tether Agents** and **Space Tether Watch** from your COSMIC panel (**COSMIC Settings → Desktop → Panel → Configure panel applets**).

### Quick Uninstall (`just`)

```bash
just uninstall
```

### Manual Uninstall

```bash
# 1. Stop, disable, and remove systemd user units
systemctl --user disable --now space-tether-usage.timer space-tether-crash.service
rm -f ~/.config/systemd/user/space-tether-usage.service \
      ~/.config/systemd/user/space-tether-usage.timer \
      ~/.config/systemd/user/space-tether-crash.service
systemctl --user daemon-reload

# 2. Remove binaries, desktop entries, AppStream metainfo, and installed skills
rm -f ~/.local/bin/tether \
      ~/.local/bin/space-tether-app \
      ~/.local/bin/space-tether-applet \
      ~/.local/bin/space-tether-watch \
      ~/.local/bin/space-tether-crash
rm -f ~/.local/share/applications/io.github.jemraider21.SpaceTether*.desktop
rm -f ~/.local/share/metainfo/io.github.jemraider21.SpaceTether*.metainfo.xml
rm -rf ~/.local/share/space-tether/skills
```

### Optional: Purge User Config, Cache, Skill Symlinks & Secrets

```bash
# Delete any API keys stored in GNOME Keyring / KWallet (run before removing `tether`)
tether secret delete gemini

# Remove RON config, generated TUI themes, cache, and local Git sync repository
rm -rf ~/.config/cosmic/io.github.jemraider21.SpaceTether \
       ~/.config/space-tether \
       ~/.cache/space-tether \
       ~/.local/share/space-tether

# Remove harness skill symlinks created by `tether skills sync`
rm -f ~/.claude/skills/{cosmic-config-ron,diagnose-crash,libcosmic-applet-dev} \
      ~/.codex/skills/{cosmic-config-ron,diagnose-crash,libcosmic-applet-dev} \
      ~/.config/opencode/skills/{cosmic-config-ron,diagnose-crash,libcosmic-applet-dev}
```

## Implementation Status

- **Phase 1 — Foundation:** `space-tether-common` & `tether` CLI (`space-tether-core`) — validated COSMIC RON config with snapshot backups, `CommandRunner` trait (native + `flatpak-spawn --host`), `oo7` Secret Service integration, `TerminalProfile` & `GuardrailPolicy`, Git multi-machine sync, hardware-aware model defaults, and local/cloud discovery.
- **Phase 2 — Panel Centerpiece:** `space-tether-applet` (`libcosmic` panel applet with live `notify` watchers on `usage.json` and RON config, quota bars, agent switcher, quick actions, middle-click terminal launch) & 15-minute `space-tether-usage.timer`.
- **Phase 3 — Desktop Hub & Onboarding:** `space-tether-app` (`libcosmic` desktop hub with Overview quota cards & daily token burn chart, Agents & Setup with guardrails/`mise` installers/hardware defaults/`oo7` keyring form, Skills & Theming with per-skill toggles & COSMIC accent preview, Crash & Watch, and built-in Chat).
- **Phase 4 — System Automation & Supervision:** `space-tether-crash` (`systemd-coredump` journal tailer with 60s deduplication, `muted_apps` filtering, `org.freedesktop.Notifications` interactive Diagnose/Mute actions, and live COSMIC-to-TUI theme sync) & `space-tether-watch` (`libcosmic` Unix socket blocked-session badge applet with pulsing indicator and focus support).
