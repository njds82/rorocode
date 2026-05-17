use super::{Message, Provider};
use anyhow::Result;
use async_trait::async_trait;
use reqwest::Client;
use serde_json::{json, Value};
use tokio::sync::mpsc::UnboundedSender;

pub struct GeminiProvider {
    id: String, label: String, model: String, api_key: String, client: Client,
}

impl GeminiProvider {
    pub fn new(id: &str, label: &str, model: &str, api_key: &str) -> Self {
        Self {
            id: id.to_string(), label: label.to_string(),
            model: model.to_string(), api_key: api_key.to_string(),
            client: Client::builder().timeout(std::time::Duration::from_secs(120)).build().unwrap_or_default(),
        }
    }

    fn build_body(&self, messages: &[Message]) -> Value {
        let system_text: String = messages.iter().filter(|m| m.role == "system")
            .map(|m| m.content.as_str()).collect::<Vec<_>>().join("\n");
        let contents: Vec<Value> = messages.iter().filter(|m| m.role != "system").map(|m| {
            let role = if m.role == "user" { "user" } else { "model" };
            json!({"role": role, "parts": [{"text": m.content}]})
        }).collect();
        let mut body = json!({"contents": contents, "generationConfig": {"maxOutputTokens": 8192, "temperature": 0.7}});
        if !system_text.is_empty() {
            body["systemInstruction"] = json!({"parts": [{"text": system_text}]});
        }
        body
    }
}

#[async_trait]
impl Provider for GeminiProvider {
    fn id(&self) -> &str { &self.id }
    fn label(&self) -> &str { &self.label }
    fn provider_name(&self) -> &str { "Google Gemini" }
    fn model(&self) -> &str { &self.model }

    async fn complete(&self, messages: &[Message]) -> Result<String> {
        let url = format!(
            "https://generativelanguage.googleapis.com/v1beta/models/{}:generateContent?key={}",
            self.model, self.api_key
        );
        let resp = self.client.post(&url).json(&self.build_body(messages)).send().await?;
        if !resp.status().is_success() {
            anyhow::bail!("Gemini HTTP {}: {}", resp.status(), resp.text().await.unwrap_or_default());
        }
        let data: Value = resp.json().await?;
        if let Some(r) = data["promptFeedback"]["blockReason"].as_str() {
            anyhow::bail!("Gemini blocked: {}", r);
        }
        let text = data["candidates"][0]["content"]["parts"][0]["text"].as_str().unwrap_or("").to_string();
        if text.is_empty() { anyhow::bail!("Empty Gemini response: {:?}", data); }
        Ok(text)
    }

    async fn complete_stream(&self, messages: &[Message], tx: UnboundedSender<String>) -> Result<String> {
        let url = format!(
            "https://generativelanguage.googleapis.com/v1beta/models/{}:streamGenerateContent?alt=sse&key={}",
            self.model, self.api_key
        );
        let resp = self.client.post(&url)
            .header("Content-Type", "application/json")
            .json(&self.build_body(messages))
            .send().await?;

        if !resp.status().is_success() {
            anyhow::bail!("Gemini stream HTTP {}: {}", resp.status(), resp.text().await.unwrap_or_default());
        }

        let body = resp.text().await?;
        let mut full = String::new();

        for line in body.lines() {
            let line = line.trim();
            if !line.starts_with("data: ") { continue; }
            let data = &line["data: ".len()..];
            if let Ok(v) = serde_json::from_str::<Value>(data) {
                if let Some(part_text) = v["candidates"][0]["content"]["parts"][0]["text"].as_str() {
                    full.push_str(part_text);
                    let _ = tx.send(part_text.to_string());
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
