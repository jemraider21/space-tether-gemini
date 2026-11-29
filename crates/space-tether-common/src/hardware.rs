use serde::{Deserialize, Serialize};
use std::fs;

/// Hardware summary parsed from Linux `/proc/meminfo` for first-run onboarding defaults.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HardwareProfile {
    pub total_ram_mib: u64,
    pub available_ram_mib: u64,
    pub constrained_cpu_laptop: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum RecommendationTier {
    LocalCpuOnly,
    FreeCloud,
}

/// Hardware-aware zero-cost model recommendation surfaced during onboarding or `tether discover`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModelRecommendation {
    pub tier: RecommendationTier,
    pub provider_id: String,
    pub model_name: String,
    pub pull_id: Option<String>,
    pub approx_size_gb: Option<String>,
    pub rationale: String,
}

impl HardwareProfile {
    /// Reads `/proc/meminfo` to inspect installed and available system RAM.
    pub fn detect() -> Self {
        let raw = fs::read_to_string("/proc/meminfo").unwrap_or_default();
        Self::parse_meminfo(&raw)
    }

    pub fn parse_meminfo(raw: &str) -> Self {
        let mut total_kib = 0u64;
        let mut avail_kib = 0u64;

        for line in raw.lines() {
            if let Some(rest) = line.strip_prefix("MemTotal:") {
                total_kib = parse_kib_field(rest);
            } else if let Some(rest) = line.strip_prefix("MemAvailable:") {
                avail_kib = parse_kib_field(rest);
            }
        }

        let total_ram_mib = total_kib / 1024;
        let available_ram_mib = avail_kib / 1024;
        // <= 10 GiB (covers 8 GB laptops where reported MemTotal is ~7.5–8.0 GiB)
        let constrained_cpu_laptop = total_ram_mib <= 10 * 1024;

        Self {
            total_ram_mib,
            available_ram_mib,
            constrained_cpu_laptop,
        }
    }

    /// Returns default zero-cost local CPU (`Q4_K_M` under ~3.5 GB) and free cloud recommendations.
    pub fn recommended_defaults(&self) -> Vec<ModelRecommendation> {
        vec![
            ModelRecommendation {
                tier: RecommendationTier::LocalCpuOnly,
                provider_id: "ollama".to_string(),
                model_name: "Phi-4 Mini (3.8B)".to_string(),
                pull_id: Some("phi4-mini".to_string()),
                approx_size_gb: Some("~2.5 GB".to_string()),
                rationale: "CPU-only sweet spot (~15-25 tok/s); strong coding and reasoning (text-only).".to_string(),
            },
            ModelRecommendation {
                tier: RecommendationTier::LocalCpuOnly,
                provider_id: "ollama".to_string(),
                model_name: "Qwen 3.5 4B".to_string(),
                pull_id: Some("qwen3.5:4b".to_string()),
                approx_size_gb: Some("~3.4 GB".to_string()),
                rationale: "Best all-rounder; supports coding, tool calling, thinking mode, and vision with ~4.5 GB OS headroom on 8 GB RAM.".to_string(),
            },
            ModelRecommendation {
                tier: RecommendationTier::LocalCpuOnly,
                provider_id: "ollama".to_string(),
                model_name: "IBM Granite 4.2 3B".to_string(),
                pull_id: Some("granite4:3b".to_string()),
                approx_size_gb: Some("~2.3 GB".to_string()),
                rationale: "Purpose-built for lightweight agentic workflows and tool calling on constrained laptops.".to_string(),
            },
            ModelRecommendation {
                tier: RecommendationTier::LocalCpuOnly,
                provider_id: "ollama".to_string(),
                model_name: "Qwen 3 1.7B".to_string(),
                pull_id: Some("qwen3:1.7b".to_string()),
                approx_size_gb: Some("~1.2 GB".to_string()),
                rationale: "Ultra-fast fallback (~25-40 tok/s on CPU) when running heavy background apps.".to_string(),
            },
            ModelRecommendation {
                tier: RecommendationTier::FreeCloud,
                provider_id: "gemini".to_string(),
                model_name: "Google Gemini API (AI Studio)".to_string(),
                pull_id: None,
                approx_size_gb: None,
                rationale: "Primary free cloud default — ongoing rate-limited free tier that does not expire.".to_string(),
            },
            ModelRecommendation {
                tier: RecommendationTier::FreeCloud,
                provider_id: "mistral".to_string(),
                model_name: "Mistral (La Plateforme Experiment Tier)".to_string(),
                pull_id: None,
                approx_size_gb: None,
                rationale: "Secondary free cloud option with ongoing rate-limited API access for lightweight personal use.".to_string(),
            },
        ]
    }
}

fn parse_kib_field(rest: &str) -> u64 {
    rest.split_whitespace()
        .next()
        .and_then(|s| s.parse::<u64>().ok())
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_8gb_meminfo() {
        let sample = "\
MemTotal:        8052480 kB
MemFree:         1200000 kB
MemAvailable:    4500000 kB
";
        let hw = HardwareProfile::parse_meminfo(sample);
        assert_eq!(hw.total_ram_mib, 7863);
        assert_eq!(hw.available_ram_mib, 4394);
        assert!(hw.constrained_cpu_laptop);
        assert_eq!(hw.recommended_defaults().len(), 6);
    }
}
