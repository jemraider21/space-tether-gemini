# Space Tether

First-class AI coding agent workflows, Wayland panel applets, automated crash diagnosis, and multi-provider model management for **COSMIC Desktop**.

- **App ID:** `io.github.jemraider21.SpaceTether`
- **CLI Binary:** `tether`
- **Specification:** [Space Tether — Project Specification & Architecture.pdf](docs/Space%20Tether%20%E2%80%94%20Project%20Specification%20%26%20Architecture.pdf)

## Workspace Layout

```text
space-tether/
├── Cargo.toml                  # Workspace root
├── justfile                    # Build, test, and native install recipes
├── docs/                       # Architecture & project specification
├── crates/
│   ├── space-tether-common/    # Shared RON config, UsageSnapshot, IPC, Tool Registry, CommandRunner, SecretStore, Providers
│   ├── space-tether-core/      # CLI binary (`tether`): launch, prompt, default, usage-sync, skills, watch-report, sync, discover
│   ├── space-tether-app/       # Desktop hub & settings app (Phase 3)
│   ├── space-tether-applet/    # Panel applet: quota/usage popup + quick launcher (Phase 2)
│   ├── space-tether-watch/     # Panel applet: blocked-session badge via Unix socket (Phase 4)
│   └── space-tether-crash/     # Headless systemd daemon: coredump watcher + notification handoff (Phase 4)
├── skills/                     # Portable agent skills symlinked into Claude Code, Codex, and OpenCode
└── systemd/                    # systemd --user units for 15-minute usage polling and crash watching
```

## Quick Start

```bash
# Build workspace
cargo build --workspace

# Run tests
cargo test --workspace

# Inspect discovered tools, terminals, local models, and hardware recommendations
cargo run --bin tether -- discover

# View or change the default agent
cargo run --bin tether -- default
cargo run --bin tether -- default claude

# Sync portable skills into ~/.claude/skills, ~/.codex/skills, and ~/.config/opencode/skills
cargo run --bin tether -- skills sync

# Poll local usage logs and atomically write $XDG_CACHE_HOME/space-tether/usage.json
cargo run --bin tether -- usage-sync

# Install CLI and systemd user units natively
just install
```

## Roadmap

1. **Phase 1 — Foundation (Implemented):** `space-tether-common` and `space-tether-core` (`tether` CLI, validated RON config, `CommandRunner` trait, `oo7` Secret Service integration, terminal & guardrail profiles, Git sync, hardware-aware defaults, and `mise`/local provider discovery).
2. **Phase 2 — Panel Centerpiece:** `space-tether-applet` and 15-minute `usage-sync` systemd timer integration.
3. **Phase 3 — Desktop Hub & Onboarding:** `space-tether-app` with `libcosmic` sidebar views, built-in Chat, hardware-aware model picker, guardrail UI, and per-environment installers.
4. **Phase 4 — System Automation & Supervision:** `space-tether-crash` coredump daemon, `space-tether-watch` Unix socket applet, and COSMIC-to-TUI live theme sync.
