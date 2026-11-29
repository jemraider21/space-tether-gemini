---
name: cosmic-config-ron
description: Safely inspect and modify COSMIC Desktop RON configuration files under ~/.config/cosmic/.
---

# COSMIC RON Configuration Safety Guide

COSMIC Desktop stores settings as human-readable **RON (Rusty Object Notation)** files under:

```text
~/.config/cosmic/<app-id>/v<version>/<key>
```

Space Tether configuration lives at:

```text
~/.config/cosmic/io.github.jemraider21.SpaceTether/v1/
```

## Rules for Safe Editing

1. **Snapshot before editing:** Always copy the existing file to a backup before modifying any file under `~/.config/cosmic/`.
2. **Validate RON syntax before committing changes:** Run `tether config validate` or validate with a RON parser prior to replacing a live config file.
3. **Write atomically:** Write changes to a temporary file in the same directory and atomically rename it into place so `cosmic-config` watchers never read partial files.
4. **Never store secrets in RON:** API keys and OAuth tokens belong exclusively in the Linux Secret Service (GNOME Keyring / KWallet) via `tether secret set <provider>`.
