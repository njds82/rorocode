use anyhow::Result;
use async_trait::async_trait;
use serde::{Deserialize, Serialize};
use tokio::sync::mpsc::UnboundedSender;

// ── Message ───────────────────────────────────────────────────────────────────

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Message {
    pub role:    String,
    pub content: String,
}

impl Message {
    pub fn system(content: impl Into<String>) -> Self { Self { role: "system".into(),    content: content.into() } }
    pub fn user(content: impl Into<String>)   -> Self { Self { role: "user".into(),      content: content.into() } }
    pub fn assistant(content: impl Into<String>) -> Self { Self { role: "assistant".into(), content: content.into() } }
}

// ── Provider trait ────────────────────────────────────────────────────────────

#[async_trait]
pub trait Provider: Send + Sync {
    fn id(&self)            -> &str;
    fn label(&self)         -> &str;
    fn provider_name(&self) -> &str;
    fn model(&self)         -> &str;

    /// Non-streaming complete (used for orchestration/sub-agents)
    async fn complete(&self, messages: &[Message]) -> Result<String>;

    /// Streaming complete — sends delta chunks via tx, returns full text
    async fn complete_stream(
        &self,
        messages: &[Message],
        tx: UnboundedSender<String>,
    ) -> Result<String> {
        // Default: fall back to non-streaming, send result as one chunk
        let result = self.complete(messages).await?;
        for word in result.split_inclusive(' ') {
            let _ = tx.send(word.to_string());
        }
        Ok(result)
    }
}

// ── Modules ───────────────────────────────────────────────────────────────────

pub mod anthropic;
pub mod gemini;
pub mod openai_compat;

// ── Factory ───────────────────────────────────────────────────────────────────

use crate::config::ApiConfig;
use std::sync::Arc;

pub fn build_provider(cfg: &ApiConfig) -> Arc<dyn Provider> {
    match cfg.provider_kind() {
        "gemini" => Arc::new(gemini::GeminiProvider::new(
            &cfg.id, &cfg.label, &cfg.model, &cfg.api_key,
        )),
        "anthropic" => Arc::new(anthropic::AnthropicProvider::new(
            &cfg.id, &cfg.label, &cfg.model, &cfg.api_key,
        )),
        _ => Arc::new(openai_compat::OpenAICompatProvider::new(
            &cfg.id, &cfg.label, &cfg.model, &cfg.api_key,
            &cfg.resolved_base_url(), &cfg.provider,
        )),
    }
}
