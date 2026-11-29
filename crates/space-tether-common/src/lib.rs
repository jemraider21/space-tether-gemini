pub mod config;
pub mod hardware;
pub mod ipc;
pub mod launcher;
pub mod paths;
pub mod providers;
pub mod registry;
pub mod runner;
pub mod secrets;
pub mod skills;
pub mod sync;
pub mod theme_sync;
pub mod usage;

pub use config::{
    ApprovalPolicy, AuthMode, AutomatedTriggerSafeguards, GuardrailPolicy, InteractionMode,
    ProviderAdapterKind, ProviderConfig, SpaceTetherConfig, TerminalProfile,
};
pub use hardware::{HardwareProfile, ModelRecommendation, RecommendationTier};
pub use ipc::{ActiveSessionsSnapshot, CrashEvent, CrashHistory, SessionStatus, WatchEvent};
pub use providers::{DiscoveredModel, ProviderPromptRequest};
pub use registry::{InstallMethod, ToolCategory, ToolDescriptor, ToolDetection};
pub use runner::{
    CommandOutput, CommandRunner, CommandSpec, FlatpakHostCommandRunner, NativeCommandRunner,
    default_runner,
};
pub use secrets::SecretStore;
pub use theme_sync::CosmicAccentPalette;
pub use usage::{DailyTokenBurn, HostUsageRecord, ProviderUsage, UsageSnapshot};

/// Display name for Space Tether.
pub const DISPLAY_NAME: &str = "Space Tether";

/// Third-party reverse-DNS App ID for COSMIC config and future Flathub compliance.
pub const APP_ID: &str = "io.github.jemraider21.SpaceTether";

/// CLI binary name provided by `space-tether-core`.
pub const CLI_BINARY: &str = "tether";

/// Configuration schema version used under `~/.config/cosmic/<APP_ID>/v<CONFIG_VERSION>/`.
pub const CONFIG_VERSION: u64 = 1;
