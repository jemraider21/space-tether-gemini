prefix := env_var_or_default("PREFIX", env_var("HOME") / ".local")
bindir := prefix / "bin"
apps_dir := prefix / "share/applications"
metainfo_dir := prefix / "share/metainfo"
systemd_user_dir := env_var_or_default("XDG_CONFIG_HOME", env_var("HOME") / ".config") / "systemd/user"
skills_share_dir := env_var_or_default("XDG_DATA_HOME", env_var("HOME") / ".local/share") / "space-tether/skills"

# List available recipes
default:
    @just --list

# Build the entire workspace
build:
    cargo build --workspace

# Build release binaries
build-release:
    cargo build --workspace --release

# Run all workspace tests
test:
    cargo test --workspace

# Run clippy lints across the workspace
lint:
    cargo clippy --workspace --all-targets -- -D warnings

# Format code
fmt:
    cargo fmt --all

# Install all Space Tether binaries, desktop entries, AppStream metainfo, skills, and systemd units natively
install: build-release
    install -Dm755 target/release/tether {{bindir}}/tether
    install -Dm755 target/release/space-tether-app {{bindir}}/space-tether-app
    install -Dm755 target/release/space-tether-applet {{bindir}}/space-tether-applet
    install -Dm755 target/release/space-tether-watch {{bindir}}/space-tether-watch
    install -Dm755 target/release/space-tether-crash {{bindir}}/space-tether-crash
    install -Dm644 resources/io.github.jemraider21.SpaceTether.desktop {{apps_dir}}/io.github.jemraider21.SpaceTether.desktop
    install -Dm644 resources/io.github.jemraider21.SpaceTether.Applet.desktop {{apps_dir}}/io.github.jemraider21.SpaceTether.Applet.desktop
    install -Dm644 resources/io.github.jemraider21.SpaceTether.Watch.desktop {{apps_dir}}/io.github.jemraider21.SpaceTether.Watch.desktop
    install -Dm644 resources/io.github.jemraider21.SpaceTether.metainfo.xml {{metainfo_dir}}/io.github.jemraider21.SpaceTether.metainfo.xml
    install -Dm644 resources/io.github.jemraider21.SpaceTether.Applets.metainfo.xml {{metainfo_dir}}/io.github.jemraider21.SpaceTether.Applets.metainfo.xml
    mkdir -p {{skills_share_dir}}
    cp -r skills/* {{skills_share_dir}}/
    install -Dm644 systemd/space-tether-usage.service {{systemd_user_dir}}/space-tether-usage.service
    install -Dm644 systemd/space-tether-usage.timer {{systemd_user_dir}}/space-tether-usage.timer
    install -Dm644 systemd/space-tether-crash.service {{systemd_user_dir}}/space-tether-crash.service
    @echo "Installed Space Tether binaries to {{bindir}}"
    @echo "Enable services with:"
    @echo "  systemctl --user daemon-reload"
    @echo "  systemctl --user enable --now space-tether-usage.timer space-tether-crash.service"

# Uninstall Space Tether binaries, desktop entries, AppStream metainfo, shared skills, and systemd units
uninstall:
    -systemctl --user disable --now space-tether-usage.timer space-tether-crash.service 2>/dev/null
    rm -f {{systemd_user_dir}}/space-tether-usage.service
    rm -f {{systemd_user_dir}}/space-tether-usage.timer
    rm -f {{systemd_user_dir}}/space-tether-crash.service
    -systemctl --user daemon-reload 2>/dev/null
    rm -f {{bindir}}/tether
    rm -f {{bindir}}/space-tether-app
    rm -f {{bindir}}/space-tether-applet
    rm -f {{bindir}}/space-tether-watch
    rm -f {{bindir}}/space-tether-crash
    rm -f {{apps_dir}}/io.github.jemraider21.SpaceTether.desktop
    rm -f {{apps_dir}}/io.github.jemraider21.SpaceTether.Applet.desktop
    rm -f {{apps_dir}}/io.github.jemraider21.SpaceTether.Watch.desktop
    rm -f {{metainfo_dir}}/io.github.jemraider21.SpaceTether.metainfo.xml
    rm -f {{metainfo_dir}}/io.github.jemraider21.SpaceTether.Applets.metainfo.xml
    rm -rf {{skills_share_dir}}
    @echo "Uninstalled Space Tether. User config, cache, and keyring secrets were preserved."
