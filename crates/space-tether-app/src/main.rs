use clap::Parser;
use space_tether_common::{APP_ID, SpaceTetherConfig};

/// Space Tether desktop hub and settings application (Phase 3 libcosmic UI scaffold).
#[derive(Debug, Parser)]
#[command(name = "space-tether-app", version, about)]
struct Args {
    /// Open directly to a specific settings page (overview, agents, skills, crash, chat).
    #[arg(long)]
    page: Option<String>,
}

fn main() -> anyhow::Result<()> {
    let args = Args::parse();
    let config = SpaceTetherConfig::load_or_default()?;
    println!(
        "Space Tether Desktop Hub ({APP_ID}) — Phase 3 libcosmic UI placeholder\n\
         Requested page: {}\n\
         Default agent: {}",
        args.page.as_deref().unwrap_or("overview"),
        config.default_agent
    );
    Ok(())
}
