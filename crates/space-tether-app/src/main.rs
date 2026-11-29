mod app;
mod views;

use clap::Parser;
use cosmic::app::Settings;
use cosmic::iced::Size;
use tracing_subscriber::EnvFilter;

/// Space Tether desktop hub and settings application.
#[derive(Debug, Parser)]
#[command(name = "space-tether-app", version, about)]
struct Args {
    /// Open directly to a specific page (overview, agents, skills, crash, chat).
    #[arg(long)]
    page: Option<String>,
}

fn main() -> cosmic::iced::Result {
    tracing_subscriber::fmt()
        .with_env_filter(EnvFilter::from_default_env())
        .with_target(false)
        .init();

    let args = Args::parse();
    let initial_page = app::Page::from_cli_arg(args.page.as_deref());
    let settings = Settings::default().size(Size::new(1080.0, 760.0));
    cosmic::app::run::<app::SpaceTetherApp>(settings, app::Flags { initial_page })
}
