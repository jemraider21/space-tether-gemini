use anyhow::{Context, Result, anyhow};
use reqwest::Client;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::Path;
use std::time::Duration;

use crate::config::{ProviderAdapterKind, ProviderConfig};
use crate::paths;

/// Model entry discovered from a local server (Ollama/LM Studio) or cloud `/models` endpoint.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DiscoveredModel {
    pub provider_id: String,
    pub id: String,
    pub parameter_size: Option<String>,
    pub quantization: Option<String>,
    pub local: bool,
}

/// Request payload for direct non-interactive prompting via Rust provider adapters.
#[derive(Debug, Clone)]
pub struct ProviderPromptRequest {
    pub prompt: String,
    pub model: String,
    pub api_key: Option<String>,
}

/// Probes local Ollama (`localhost:11434/api/tags`) and LM Studio (`localhost:1234/api/v1/models`)
/// concurrently with short timeouts so startup and UI popups never block.
pub async fn discover_local_models(custom_openai_urls: &[(&str, &str)]) -> Vec<DiscoveredModel> {
    let Ok(client) = Client::builder()
        .connect_timeout(Duration::from_millis(400))
        .timeout(Duration::from_secs(2))
        .build()
    else {
        return Vec::new();
    };

    let ollama_fut = probe_ollama(&client, "http://localhost:11434/api/tags");
    let lmstudio_fut = probe_lmstudio(&client, "http://localhost:1234/api/v1/models");

    let (ollama_res, lmstudio_res) = tokio::join!(ollama_fut, lmstudio_fut);
    let mut models = Vec::new();
    models.extend(ollama_res);
    models.extend(lmstudio_res);

    for (provider_id, url) in custom_openai_urls {
        let mut discovered = probe_openai_models(&client, provider_id, url, None, true)
            .await
            .unwrap_or_default();
        models.append(&mut discovered);
    }

    models
}

/// Queries a configured provider's `/models` endpoint and returns discovered models.
pub async fn discover_provider_models(
    provider: &ProviderConfig,
    api_key: Option<&str>,
) -> Result<Vec<DiscoveredModel>> {
    let client = Client::builder()
        .connect_timeout(Duration::from_secs(3))
        .timeout(Duration::from_secs(10))
        .build()?;

    let local = provider.base_url.contains("localhost") || provider.base_url.contains("127.0.0.1");

    match provider.adapter {
        ProviderAdapterKind::OpenAiCompatible => {
            let url = format!("{}/models", provider.base_url.trim_end_matches('/'));
            probe_openai_models(&client, &provider.id, &url, api_key, local).await
        }
        ProviderAdapterKind::AnthropicCompatible => {
            let url = format!("{}/v1/models", provider.base_url.trim_end_matches('/'));
            let mut req = client.get(&url).header("anthropic-version", "2023-06-01");
            if let Some(key) = api_key {
                req = req.header("x-api-key", key);
            }
            let resp: serde_json::Value = req.send().await?.error_for_status()?.json().await?;
            let items = resp
                .get("data")
                .and_then(|v| v.as_array())
                .cloned()
                .unwrap_or_default();
            Ok(items
                .into_iter()
                .filter_map(|item| {
                    let id = item.get("id")?.as_str()?.to_string();
                    Some(DiscoveredModel {
                        provider_id: provider.id.clone(),
                        id,
                        parameter_size: None,
                        quantization: None,
                        local,
                    })
                })
                .collect())
        }
        ProviderAdapterKind::GoogleGemini => {
            let base = provider.base_url.trim_end_matches('/');
            let url = match api_key {
                Some(key) => format!("{base}/models?key={key}"),
                None => format!("{base}/models"),
            };
            let resp: serde_json::Value = client
                .get(&url)
                .send()
                .await?
                .error_for_status()?
                .json()
                .await?;
            let items = resp
                .get("models")
                .and_then(|v| v.as_array())
                .cloned()
                .unwrap_or_default();
            Ok(items
                .into_iter()
                .filter_map(|item| {
                    let raw_name = item.get("name")?.as_str()?;
                    let id = raw_name
                        .strip_prefix("models/")
                        .unwrap_or(raw_name)
                        .to_string();
                    Some(DiscoveredModel {
                        provider_id: provider.id.clone(),
                        id,
                        parameter_size: None,
                        quantization: None,
                        local: false,
                    })
                })
                .collect())
        }
    }
}

/// Persists discovered models to `$XDG_CACHE_HOME/space-tether/models.json` for instant applet popups.
pub fn save_models_cache(models: &[DiscoveredModel]) -> Result<()> {
    let path = paths::models_cache_file()?;
    save_models_cache_to(&path, models)
}

pub fn save_models_cache_to(path: &Path, models: &[DiscoveredModel]) -> Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let json = serde_json::to_string_pretty(models)?;
    fs::write(path, format!("{json}\n"))?;
    Ok(())
}

/// Loads cached models from `$XDG_CACHE_HOME/space-tether/models.json` if present.
pub fn load_models_cache() -> Result<Vec<DiscoveredModel>> {
    let path = paths::models_cache_file()?;
    if !path.exists() {
        return Ok(Vec::new());
    }
    let raw = fs::read_to_string(&path)?;
    Ok(serde_json::from_str(&raw)?)
}

/// Sends a single non-interactive prompt through the provider's Rust HTTP adapter
/// (`OpenAiCompatible`, `AnthropicCompatible`, or `GoogleGemini`).
pub async fn run_provider_prompt(
    provider: &ProviderConfig,
    req: &ProviderPromptRequest,
) -> Result<String> {
    let client = Client::builder().timeout(Duration::from_secs(120)).build()?;
    let base = provider.base_url.trim_end_matches('/');

    match provider.adapter {
        ProviderAdapterKind::OpenAiCompatible => {
            let url = format!("{base}/chat/completions");
            let mut http = client.post(&url).json(&serde_json::json!({
                "model": req.model,
                "messages": [{ "role": "user", "content": req.prompt }],
                "stream": false
            }));
            if let Some(key) = &req.api_key {
                http = http.bearer_auth(key);
            }
            let body: serde_json::Value = http
                .send()
                .await
                .with_context(|| format!("request to {url} failed"))?
                .error_for_status()?
                .json()
                .await?;
            body.pointer("/choices/0/message/content")
                .and_then(|v| v.as_str())
                .map(ToString::to_string)
                .ok_or_else(|| anyhow!("unexpected OpenAI-compatible response payload"))
        }
        ProviderAdapterKind::AnthropicCompatible => {
            let url = if base.ends_with("/v1") {
                format!("{base}/messages")
            } else {
                format!("{base}/v1/messages")
            };
            let mut http = client
                .post(&url)
                .header("anthropic-version", "2023-06-01")
                .json(&serde_json::json!({
                    "model": req.model,
                    "max_tokens": 2048,
                    "messages": [{ "role": "user", "content": req.prompt }]
                }));
            if let Some(key) = &req.api_key {
                http = http.header("x-api-key", key);
            }
            let body: serde_json::Value = http
                .send()
                .await
                .with_context(|| format!("request to {url} failed"))?
                .error_for_status()?
                .json()
                .await?;
            body.pointer("/content/0/text")
                .and_then(|v| v.as_str())
                .map(ToString::to_string)
                .ok_or_else(|| anyhow!("unexpected Anthropic-compatible response payload"))
        }
        ProviderAdapterKind::GoogleGemini => {
            let key = req
                .api_key
                .as_deref()
                .ok_or_else(|| anyhow!("Google Gemini adapter requires an API key"))?;
            let url = format!("{base}/models/{}:generateContent?key={key}", req.model);
            let body: serde_json::Value = client
                .post(&url)
                .json(&serde_json::json!({
                    "contents": [{ "parts": [{ "text": req.prompt }] }]
                }))
                .send()
                .await
                .context("request to Gemini endpoint failed")?
                .error_for_status()?
                .json()
                .await?;
            body.pointer("/candidates/0/content/parts/0/text")
                .and_then(|v| v.as_str())
                .map(ToString::to_string)
                .ok_or_else(|| anyhow!("unexpected Google Gemini response payload"))
        }
    }
}

async fn probe_ollama(client: &Client, url: &str) -> Vec<DiscoveredModel> {
    let Ok(resp) = client.get(url).send().await else {
        return Vec::new();
    };
    let Ok(body) = resp.json::<serde_json::Value>().await else {
        return Vec::new();
    };
    parse_ollama_tags(&body)
}

async fn probe_lmstudio(client: &Client, url: &str) -> Vec<DiscoveredModel> {
    let Ok(resp) = client.get(url).send().await else {
        return Vec::new();
    };
    let Ok(body) = resp.json::<serde_json::Value>().await else {
        return Vec::new();
    };
    parse_lmstudio_models(&body)
}

async fn probe_openai_models(
    client: &Client,
    provider_id: &str,
    url: &str,
    api_key: Option<&str>,
    local: bool,
) -> Result<Vec<DiscoveredModel>> {
    let mut req = client.get(url);
    if let Some(key) = api_key {
        req = req.bearer_auth(key);
    }
    let body: serde_json::Value = req.send().await?.error_for_status()?.json().await?;
    let items = body
        .get("data")
        .and_then(|v| v.as_array())
        .cloned()
        .unwrap_or_default();
    Ok(items
        .into_iter()
        .filter_map(|item| {
            let id = item.get("id")?.as_str()?.to_string();
            Some(DiscoveredModel {
                provider_id: provider_id.to_string(),
                id,
                parameter_size: None,
                quantization: None,
                local,
            })
        })
        .collect())
}

pub fn parse_ollama_tags(body: &serde_json::Value) -> Vec<DiscoveredModel> {
    body.get("models")
        .and_then(|v| v.as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(|m| {
                    let id = m.get("name")?.as_str()?.to_string();
                    let details = m.get("details");
                    let parameter_size = details
                        .and_then(|d| d.get("parameter_size"))
                        .and_then(|v| v.as_str())
                        .map(ToString::to_string);
                    let quantization = details
                        .and_then(|d| d.get("quantization_level"))
                        .and_then(|v| v.as_str())
                        .map(ToString::to_string);
                    Some(DiscoveredModel {
                        provider_id: "ollama".to_string(),
                        id,
                        parameter_size,
                        quantization,
                        local: true,
                    })
                })
                .collect()
        })
        .unwrap_or_default()
}

pub fn parse_lmstudio_models(body: &serde_json::Value) -> Vec<DiscoveredModel> {
    let arr = body
        .get("models")
        .or_else(|| body.get("data"))
        .and_then(|v| v.as_array());

    arr.map(|items| {
        items
            .iter()
            .filter_map(|m| {
                let id = m
                    .get("key")
                    .or_else(|| m.get("id"))
                    .and_then(|v| v.as_str())?
                    .to_string();
                let quantization = m
                    .get("quantization")
                    .and_then(|q| q.get("name").or(Some(q)))
                    .and_then(|v| v.as_str())
                    .map(ToString::to_string);
                let parameter_size = m
                    .get("params_string")
                    .and_then(|v| v.as_str())
                    .map(ToString::to_string);
                Some(DiscoveredModel {
                    provider_id: "lmstudio".to_string(),
                    id,
                    parameter_size,
                    quantization,
                    local: true,
                })
            })
            .collect()
    })
    .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_ollama_and_lmstudio_payloads() {
        let ollama = serde_json::json!({
            "models": [{
                "name": "qwen3.5:4b",
                "details": {
                    "parameter_size": "4B",
                    "quantization_level": "Q4_K_M"
                }
            }]
        });
        let parsed = parse_ollama_tags(&ollama);
        assert_eq!(parsed.len(), 1);
        assert_eq!(parsed[0].id, "qwen3.5:4b");
        assert_eq!(parsed[0].parameter_size.as_deref(), Some("4B"));
        assert_eq!(parsed[0].quantization.as_deref(), Some("Q4_K_M"));

        let lmstudio = serde_json::json!({
            "data": [{
                "id": "phi-4-mini-instruct",
                "quantization": "Q4_K_M",
                "params_string": "3.8B"
            }]
        });
        let parsed_lms = parse_lmstudio_models(&lmstudio);
        assert_eq!(parsed_lms.len(), 1);
        assert_eq!(parsed_lms[0].id, "phi-4-mini-instruct");
        assert_eq!(parsed_lms[0].quantization.as_deref(), Some("Q4_K_M"));
    }
}
