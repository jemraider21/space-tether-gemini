prefix := env_var_or_default("PREFIX", env_var("HOME") / ".local")
bindir := prefix / "bin"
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
    cargo clippy --workspace --all-targets

# Format code
fmt:
    cargo fmt --all

# Install the `tether` CLI, portable skills, and systemd user units natively
install: build-release
    install -Dm755 target/release/tether {{bindir}}/tether
    mkdir -p {{skills_share_dir}}
    cp -r skills/* {{skills_share_dir}}/
    install -Dm644 systemd/space-tether-usage.service {{systemd_user_dir}}/space-tether-usage.service
    install -Dm644 systemd/space-tether-usage.timer {{systemd_user_dir}}/space-tether-usage.timer
    install -Dm644 systemd/space-tether-crash.service {{systemd_user_dir}}/space-tether-crash.service
    @echo "Installed tether to {{bindir}}/tether"
    @echo "Enable usage polling with: systemctl --user daemon-reload && systemctl --user enable --now space-tether-usage.timer"
