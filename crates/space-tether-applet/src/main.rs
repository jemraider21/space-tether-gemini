use space_tether_common::{APP_ID, SpaceTetherConfig, paths};

fn main() -> anyhow::Result<()> {
    let config = SpaceTetherConfig::load_or_default()?;
    let usage_path = paths::usage_cache_file()?;
    println!(
        "Space Tether Panel Applet ({APP_ID}) — Phase 2 libcosmic applet placeholder\n\
         Default agent: {}\n\
         Usage cache: {}",
        config.default_agent,
        usage_path.display()
    );
    Ok(())
}
