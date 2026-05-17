use super::{Message, Provider};
use anyhow::Result;
use async_trait::async_trait;
use reqwest::Client;
use serde_json::{json, Value};
use tokio::sync::mpsc::UnboundedSender;

pub struct AnthropicProvider {
    id: String, label: String, model: String, api_key: String, client: Client,
}

impl AnthropicProvider {
    pub fn new(id: &str, label: &str, model: &str, api_key: &str) -> Self {
        Self {
            id: id.to_string(), label: label.to_string(),
            model: model.to_string(), api_key: api_key.to_string(),
            client: Client::builder().timeout(std::time::Duration::from_secs(120)).build().unwrap_or_default(),
        }
    }

    fn build_body(&self, messages: &[Message], stream: bool) -> Value {
        let system_text: String = messages.iter().filter(|m| m.role == "system")
            .map(|m| m.content.as_str()).collect::<Vec<_>>().join("\n");
        let msgs: Vec<Value> = messages.iter().filter(|m| m.role != "system")
            .map(|m| json!({"role": m.role, "content": m.content})).collect();
        let mut body = json!({"model": self.model, "max_tokens": 4096, "messages": msgs});
        if stream { body["stream"] = json!(true); }
        if !system_text.is_empty() { body["system"] = json!(system_text); }
        body
    }
}

#[async_trait]
impl Provider for AnthropicProvider {
    fn id(&self) -> &str { &self.id }
    fn label(&self) -> &str { &self.label }
    fn provider_name(&self) -> &str { "Anthropic" }
    fn model(&self) -> &str { &self.model }

    async fn complete(&self, messages: &[Message]) -> Result<String> {
        let resp = self.client.post("https://api.anthropic.com/v1/messages")
            .header("x-api-key", &self.api_key)
            .header("anthropic-version", "2023-06-01")
            .header("content-type", "application/json")
            .json(&self.build_body(messages, false)).send().await?;
        if !resp.status().is_success() {
            anyhow::bail!("Anthropic HTTP {}: {}", resp.status(), resp.text().await.unwrap_or_default());
        }
        let data: Value = resp.json().await?;
        let text = data["content"][0]["text"].as_str().unwrap_or("").to_string();
        if text.is_empty() { anyhow::bail!("Empty Anthropic response: {:?}", data); }
        Ok(text)
    }

    async fn complete_stream(&self, messages: &[Message], tx: UnboundedSender<String>) -> Result<String> {
        let resp = self.client.post("https://api.anthropic.com/v1/messages")
            .header("x-api-key", &self.api_key)
            .header("anthropic-version", "2023-06-01")
            .header("content-type", "application/json")
            .json(&self.build_body(messages, true)).send().await?;
        if !resp.status().is_success() {
            anyhow::bail!("Anthropic stream HTTP {}: {}", resp.status(), resp.text().await.unwrap_or_default());
        }

        let body = resp.text().await?;
        let mut full = String::new();

        for line in body.lines() {
            let line = line.trim();
            if !line.starts_with("data: ") { continue; }
            let data = &line["data: ".len()..];
            if let Ok(v) = serde_json::from_str::<Value>(data) {
                if v["type"].as_str() == Some("content_block_delta") {
                    if let Some(delta) = v["delta"]["text"].as_str() {
                        full.push_str(delta);
                        let _ = tx.send(delta.to_string());
                    }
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
