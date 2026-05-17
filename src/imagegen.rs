//! imagegen.rs — Image generation from any configured API
//!
//! Agents request image generation via:
//!   <generate_image prompt="..." model="dall-e-3" size="1024x1024" filename="output.png"/>
//!
//! The tool auto-detects which provider to use based on the model name,
//! then matches it against the user's configured APIs.
//! Images are saved as PNG/JPEG files in the working directory.

use anyhow::{Context, Result};
use base64::{engine::general_purpose::STANDARD as B64, Engine};
use reqwest::Client;
use serde_json::{json, Value};
use std::path::PathBuf;
use std::time::Duration;

// ── ImageRequest ─────────────────────────────────────────────────────────────

#[derive(Debug, Clone)]
pub struct ImageRequest {
    pub prompt:   String,
    pub model:    String,   // e.g. "dall-e-3", "flux-schnell", "imagen-3"
    pub size:     String,   // e.g. "1024x1024"
    pub filename: String,   // saved relative to workdir
}

impl ImageRequest {
    pub fn description(&self) -> String {
        format!("Generate image: \"{}\" → {}", &self.prompt[..self.prompt.len().min(60)], self.filename)
    }
}

// ── Provider detection ────────────────────────────────────────────────────────

#[derive(Debug, Clone, PartialEq)]
enum ImgProvider { OpenAI, Gemini, OpenRouter, Unknown }

fn detect_provider(model: &str) -> ImgProvider {
    let m = model.to_lowercase();
    if m.contains("dall-e") || m.contains("dalle") {
        ImgProvider::OpenAI
    } else if m.contains("imagen") || m.contains("gemini") {
        ImgProvider::Gemini
    } else if m.contains("flux") || m.contains("stable-diffusion") || m.contains("sd-") {
        ImgProvider::OpenRouter
    } else {
        ImgProvider::Unknown
    }
}

// ── Main entry ───────────────────────────────────────────────────────────────

/// Generate an image and save it to `workdir/filename`.
/// `apis` is the list of configured API keys from config.
pub async fn generate(
    req:     &ImageRequest,
    apis:    &[crate::config::ApiConfig],
    workdir: &PathBuf,
) -> Result<String> {
    let provider = detect_provider(&req.model);

    // Find a matching API key
    let api = find_api(apis, &provider, &req.model)
        .ok_or_else(|| anyhow::anyhow!(
            "No configured API found for model '{}'. Add one with /add.", req.model
        ))?;

    let image_bytes = match provider {
        ImgProvider::OpenAI    => gen_openai(req, &api.api_key).await?,
        ImgProvider::Gemini    => gen_gemini(req, &api.api_key).await?,
        ImgProvider::OpenRouter => gen_openrouter(req, &api.api_key).await?,
        ImgProvider::Unknown   => {
            // Try OpenAI-compatible as fallback
            gen_openai_compat(req, &api.api_key, &api.resolved_base_url()).await?
        }
    };

    // Save file
    let out_path = workdir.join(&req.filename);
    if let Some(parent) = out_path.parent() {
        tokio::fs::create_dir_all(parent).await?;
    }
    tokio::fs::write(&out_path, &image_bytes).await
        .with_context(|| format!("Failed to save image to {:?}", out_path))?;

    Ok(format!(
        "✓ Image saved → {} ({} bytes, model: {})",
        req.filename,
        image_bytes.len(),
        req.model
    ))
}

// ── API matching ─────────────────────────────────────────────────────────────

fn find_api<'a>(
    apis:     &'a [crate::config::ApiConfig],
    provider: &ImgProvider,
    model:    &str,
) -> Option<&'a crate::config::ApiConfig> {
    // First try: exact model name in any API config
    if let Some(api) = apis.iter().find(|a| a.model.to_lowercase() == model.to_lowercase()) {
        return Some(api);
    }
    // Second try: match by provider type
    let preferred = match provider {
        ImgProvider::OpenAI    => "openai",
        ImgProvider::Gemini    => "gemini",
        ImgProvider::OpenRouter => "openrouter",
        ImgProvider::Unknown   => "",
    };
    if !preferred.is_empty() {
        if let Some(api) = apis.iter().find(|a| a.provider == preferred) {
            return Some(api);
        }
    }
    // Fallback: any API
    apis.first()
}

// ── OpenAI DALL-E ─────────────────────────────────────────────────────────────

async fn gen_openai(req: &ImageRequest, api_key: &str) -> Result<Vec<u8>> {
    let client = http_client();
    let body = json!({
        "model":   req.model,
        "prompt":  req.prompt,
        "n":       1,
        "size":    req.size,
        "response_format": "b64_json",
    });

    let resp: Value = client
        .post("https://api.openai.com/v1/images/generations")
        .bearer_auth(api_key)
        .json(&body)
        .send().await?
        .json().await?;

    let b64 = resp["data"][0]["b64_json"]
        .as_str()
        .ok_or_else(|| anyhow::anyhow!("OpenAI: no image data. Response: {}", resp))?;

    Ok(B64.decode(b64)?)
}

// ── OpenAI-compatible (custom URL) ───────────────────────────────────────────

async fn gen_openai_compat(req: &ImageRequest, api_key: &str, base_url: &str) -> Result<Vec<u8>> {
    let url = format!("{}/v1/images/generations", base_url.trim_end_matches('/'));
    let client = http_client();
    let body = json!({
        "model":   req.model,
        "prompt":  req.prompt,
        "n":       1,
        "size":    req.size,
        "response_format": "b64_json",
    });

    let resp: Value = client
        .post(&url)
        .bearer_auth(api_key)
        .json(&body)
        .send().await?
        .json().await?;

    let b64 = resp["data"][0]["b64_json"]
        .as_str()
        .ok_or_else(|| anyhow::anyhow!("No image data. Response: {}", resp))?;

    Ok(B64.decode(b64)?)
}

// ── Google Gemini Imagen ──────────────────────────────────────────────────────

async fn gen_gemini(req: &ImageRequest, api_key: &str) -> Result<Vec<u8>> {
    let model = if req.model.to_lowercase().contains("imagen") {
        req.model.clone()
    } else {
        "imagen-3.0-generate-002".to_string()
    };

    let url = format!(
        "https://generativelanguage.googleapis.com/v1beta/models/{}:predict?key={}",
        model, api_key
    );

    let body = json!({
        "instances": [{ "prompt": req.prompt }],
        "parameters": {
            "sampleCount": 1,
            "aspectRatio": "1:1",
        }
    });

    let resp: Value = http_client()
        .post(&url)
        .json(&body)
        .send().await?
        .json().await?;

    let b64 = resp["predictions"][0]["bytesBase64Encoded"]
        .as_str()
        .ok_or_else(|| anyhow::anyhow!("Gemini Imagen: no image. Response: {}", resp))?;

    Ok(B64.decode(b64)?)
}

// ── OpenRouter (Flux, SD, etc.) ───────────────────────────────────────────────

async fn gen_openrouter(req: &ImageRequest, api_key: &str) -> Result<Vec<u8>> {
    // OpenRouter image generation endpoint
    let body = json!({
        "model":  req.model,
        "prompt": req.prompt,
        "n":      1,
        "size":   req.size,
        "response_format": "b64_json",
    });

    let resp: Value = http_client()
        .post("https://openrouter.ai/api/v1/images/generations")
        .bearer_auth(api_key)
        .json(&body)
        .send().await?
        .json().await?;

    // Try b64_json first, then url
    if let Some(b64) = resp["data"][0]["b64_json"].as_str() {
        return Ok(B64.decode(b64)?);
    }

    if let Some(url) = resp["data"][0]["url"].as_str() {
        let bytes = http_client().get(url).send().await?.bytes().await?;
        return Ok(bytes.to_vec());
    }

    anyhow::bail!("OpenRouter: no image data. Response: {}", resp)
}

// ── XML parser ────────────────────────────────────────────────────────────────

pub fn parse_image_ops(text: &str) -> Vec<ImageRequest> {
    let mut ops  = Vec::new();
    let mut rest = text;

    while let Some(s) = rest.find("<generate_image") {
        let after = &rest[s..];
        let end   = after.find('>').unwrap_or(after.len() - 1);
        let tag   = &after[..end + 1];

        if let Some(prompt) = attr(tag, "prompt") {
            let model    = attr(tag, "model").unwrap_or_else(|| "dall-e-3".to_string());
            let size     = attr(tag, "size").unwrap_or_else(|| "1024x1024".to_string());
            let filename = attr(tag, "filename").unwrap_or_else(|| {
                let safe: String = prompt.chars()
                    .take(20)
                    .map(|c| if c.is_alphanumeric() { c } else { '_' })
                    .collect();
                format!("{}.png", safe)
            });
            ops.push(ImageRequest { prompt, model, size, filename });
        }

        rest = &after[end.min(after.len() - 1) + 1..];
        if rest.is_empty() { break; }
    }

    ops
}

fn attr(tag: &str, name: &str) -> Option<String> {
    let search = format!("{}=\"", name);
    let pos    = tag.find(&search)?;
    let after  = &tag[pos + search.len()..];
    let end    = after.find('"')?;
    Some(after[..end].to_string())
}

fn http_client() -> Client {
    Client::builder()
        .timeout(Duration::from_secs(120))
        .build()
        .unwrap_or_default()
}
