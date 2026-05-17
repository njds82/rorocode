use anyhow::Result;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

// ─────────────────────────────────────────────
//  Mode
// ─────────────────────────────────────────────

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
pub enum Mode {
    Plan,
    #[default]
    Safe,
    Max,
}

impl std::fmt::Display for Mode {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Mode::Plan => write!(f, "📋 Plan"),
            Mode::Safe => write!(f, "🔒 Safe"),
            Mode::Max  => write!(f, "⚡ Max"),
        }
    }
}

impl Mode {
    pub fn from_str(s: &str) -> Option<Self> {
        match s.to_lowercase().as_str() {
            "plan" => Some(Mode::Plan),
            "safe" => Some(Mode::Safe),
            "max"  => Some(Mode::Max),
            _ => None,
        }
    }

    pub fn description(&self) -> &str {
        match self {
            Mode::Plan => "Agents plan only — no file or terminal access",
            Mode::Safe => "Agents ask permission before touching files/terminal",
            Mode::Max  => "Agents have full access to files and terminal",
        }
    }
}

// ─────────────────────────────────────────────
//  Provider catalogue (100+ supported)
// ─────────────────────────────────────────────

pub struct ProviderInfo {
    pub id:       &'static str,
    pub name:     &'static str,
    pub base_url: &'static str,
    pub kind:     &'static str, // "openai_compat" | "gemini" | "anthropic"
    pub free:     bool,
}

pub const PROVIDERS: &[ProviderInfo] = &[
    ProviderInfo { id: "openrouter",   name: "OpenRouter",      base_url: "https://openrouter.ai/api",              kind: "openai_compat", free: true  },
    ProviderInfo { id: "gemini",       name: "Google Gemini",   base_url: "",                                        kind: "gemini",        free: true  },
    ProviderInfo { id: "groq",         name: "Groq",            base_url: "https://api.groq.com/openai",             kind: "openai_compat", free: true  },
    ProviderInfo { id: "together",     name: "Together AI",     base_url: "https://api.together.xyz",                kind: "openai_compat", free: false },
    ProviderInfo { id: "deepseek",     name: "DeepSeek",        base_url: "https://api.deepseek.com",                kind: "openai_compat", free: false },
    ProviderInfo { id: "xai",          name: "xAI (Grok)",      base_url: "https://api.x.ai",                        kind: "openai_compat", free: false },
    ProviderInfo { id: "mistral",      name: "Mistral AI",      base_url: "https://api.mistral.ai",                  kind: "openai_compat", free: false },
    ProviderInfo { id: "openai",       name: "OpenAI",          base_url: "https://api.openai.com",                  kind: "openai_compat", free: false },
    ProviderInfo { id: "anthropic",    name: "Anthropic",       base_url: "",                                        kind: "anthropic",     free: false },
    ProviderInfo { id: "cohere",       name: "Cohere",          base_url: "https://api.cohere.com/compatibility/v1", kind: "openai_compat", free: false },
    ProviderInfo { id: "perplexity",   name: "Perplexity",      base_url: "https://api.perplexity.ai",               kind: "openai_compat", free: false },
    ProviderInfo { id: "github",       name: "GitHub Models",   base_url: "https://models.inference.ai.azure.com",   kind: "openai_compat", free: true  },
    ProviderInfo { id: "custom",       name: "Custom (OpenAI-compatible)", base_url: "",                             kind: "openai_compat", free: false },
];

pub fn find_provider(id: &str) -> Option<&'static ProviderInfo> {
    PROVIDERS.iter().find(|p| p.id == id)
}

// ─────────────────────────────────────────────
//  ApiConfig
// ─────────────────────────────────────────────

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ApiConfig {
    pub id:         String,    // unique: "gemini-1", "gemini-2", "openrouter-1"
    pub label:      String,    // user-friendly: "Gemini Free #1"
    pub provider:   String,    // "gemini" | "openai" | "anthropic" | "openrouter" | ...
    pub model:      String,    // "gemini-2.5-pro" | "gpt-4o" | ...
    pub api_key:    String,
    pub base_url:   Option<String>, // override default base URL
    pub is_primary: bool,
}

impl ApiConfig {
    pub fn provider_kind(&self) -> &str {
        find_provider(&self.provider)
            .map(|p| p.kind)
            .unwrap_or("openai_compat")
    }

    pub fn resolved_base_url(&self) -> String {
        if let Some(url) = &self.base_url {
            return url.clone();
        }
        find_provider(&self.provider)
            .map(|p| p.base_url.to_string())
            .unwrap_or_default()
    }

    pub fn short_display(&self) -> String {
        format!("[{}] {} ({})", self.id, self.label, self.model)
    }
}

// ─────────────────────────────────────────────
//  Config
// ─────────────────────────────────────────────

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct Config {
    pub apis: Vec<ApiConfig>,
    pub mode: Mode,
}

impl Config {
    pub fn config_path() -> PathBuf {
        let mut path = dirs::config_dir().unwrap_or_else(|| PathBuf::from("."));
        path.push("rorocode");
        path.push("config.toml");
        path
    }

    pub fn load() -> Result<Self> {
        let path = Self::config_path();
        if !path.exists() {
            return Ok(Self::default());
        }
        let content = std::fs::read_to_string(&path)?;
        let config: Config = toml::from_str(&content)?;
        Ok(config)
    }

    pub fn save(&self) -> Result<()> {
        let path = Self::config_path();
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let content = toml::to_string_pretty(self)?;
        std::fs::write(&path, content)?;
        Ok(())
    }

    pub fn primary_api(&self) -> Option<&ApiConfig> {
        self.apis.iter().find(|a| a.is_primary)
            .or_else(|| self.apis.first())
    }

    pub fn set_primary(&mut self, id: &str) -> bool {
        let found = self.apis.iter().any(|a| a.id == id);
        if found {
            for api in &mut self.apis {
                api.is_primary = api.id == id;
            }
        }
        found
    }

    pub fn add_api(&mut self, api: ApiConfig) {
        self.apis.retain(|a| a.id != api.id);
        // If first API, make it primary
        if self.apis.is_empty() {
            let mut api = api;
            api.is_primary = true;
            self.apis.push(api);
        } else {
            self.apis.push(api);
        }
    }

    pub fn remove_api(&mut self, id: &str) -> bool {
        let before = self.apis.len();
        self.apis.retain(|a| a.id != id);
        let removed = self.apis.len() < before;
        // Ensure someone is primary
        if removed && !self.apis.iter().any(|a| a.is_primary) {
            if let Some(first) = self.apis.first_mut() {
                first.is_primary = true;
            }
        }
        removed
    }

    pub fn next_id(&self, provider: &str) -> String {
        let count = self.apis.iter().filter(|a| a.provider == provider).count();
        format!("{}-{}", provider, count + 1)
    }
}
