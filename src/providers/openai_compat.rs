use super::{Message, Provider};
use anyhow::Result;
use async_trait::async_trait;
use reqwest::Client;
use serde_json::{json, Value};
use tokio::sync::mpsc::UnboundedSender;

pub struct OpenAICompatProvider {
    id: String, label: String, model: String,
    api_key: String, base_url: String, provider_name: String,
    client: Client,
}

impl OpenAICompatProvider {
    pub fn new(id: &str, label: &str, model: &str, api_key: &str, base_url: &str, provider: &str) -> Self {
        let provider_name = match provider {
            "openai" => "OpenAI", "deepseek" => "DeepSeek", "openrouter" => "OpenRouter",
            "xai" => "xAI (Grok)", "groq" => "Groq", "mistral" => "Mistral AI",
            "together" => "Together AI", "cohere" => "Cohere",
            "perplexity" => "Perplexity", "github" => "GitHub Models", _ => "Custom",
        };
        Self {
            id: id.to_string(), label: label.to_string(), model: model.to_string(),
            api_key: api_key.to_string(),
            base_url: base_url.trim_end_matches('/').to_string(),
            provider_name: provider_name.to_string(),
            client: Client::builder().timeout(std::time::Duration::from_secs(120)).build().unwrap_or_default(),
        }
    }
}

#[async_trait]
impl Provider for OpenAICompatProvider {
    fn id(&self) -> &str { &self.id }
    fn label(&self) -> &str { &self.label }
    fn provider_name(&self) -> &str { &self.provider_name }
    fn model(&self) -> &str { &self.model }

    async fn complete(&self, messages: &[Message]) -> Result<String> {
        let msgs: Vec<Value> = messages.iter().map(|m| json!({"role": m.role, "content": m.content})).collect();
        let resp = self.client
            .post(format!("{}/v1/chat/completions", self.base_url))
            .header("Authorization", format!("Bearer {}", self.api_key))
            .json(&json!({"model": self.model, "messages": msgs, "max_tokens": 4096}))
            .send().await?;
        if !resp.status().is_success() {
            anyhow::bail!("HTTP {}: {}", resp.status(), resp.text().await.unwrap_or_default());
        }
        let data: Value = resp.json().await?;
        let text = data["choices"][0]["message"]["content"].as_str().unwrap_or("").to_string();
        if text.is_empty() { anyhow::bail!("Empty response from {}: {:?}", self.provider_name, data); }
        Ok(text)
    }

    async fn complete_stream(&self, messages: &[Message], tx: UnboundedSender<String>) -> Result<String> {
        let msgs: Vec<Value> = messages.iter().map(|m| json!({"role": m.role, "content": m.content})).collect();
        let resp = self.client
            .post(format!("{}/v1/chat/completions", self.base_url))
            .header("Authorization", format!("Bearer {}", self.api_key))
            .json(&json!({"model": self.model, "messages": msgs, "max_tokens": 4096, "stream": true}))
            .send().await?;

        if !resp.status().is_success() {
            anyhow::bail!("HTTP {}: {}", resp.status(), resp.text().await.unwrap_or_default());
        }

        // Read full body then parse SSE lines
        let body = resp.text().await?;
        let mut full = String::new();

        for line in body.lines() {
            let line = line.trim();
            if !line.starts_with("data: ") { continue; }
            let data = &line["data: ".len()..];
            if data == "[DONE]" { break; }
            if let Ok(v) = serde_json::from_str::<Value>(data) {
                if let Some(delta) = v["choices"][0]["delta"]["content"].as_str() {
                    full.push_str(delta);
                    let _ = tx.send(delta.to_string());
                }
            }
        }

        if full.is_empty() {
            return self.complete(messages).await.map(|r| {
                for word in r.split_inclusive(' ') { let _ = tx.send(word.to_string()); }
                r
            });
        }
        Ok(full)
    }
}
