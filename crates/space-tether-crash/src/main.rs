use space_tether_common::{APP_ID, SpaceTetherConfig};

fn main() -> anyhow::Result<()> {
    let config = SpaceTetherConfig::load_or_default()?;
    println!(
        "Space Tether Crash Daemon ({APP_ID}) — Phase 4 systemd-coredump watcher placeholder\n\
         Default agent: {}\n\
         Muted apps: {:?}",
        config.default_agent, config.muted_apps
    );
    Ok(())
}
