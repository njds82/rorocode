use crate::cache::{new_shared_cache, SharedCache};
use crate::commands;
use crate::config::{ApiConfig, Config, Mode as ConfigMode};
use crate::orchestrator::{AgentMessage, OrchestratorEvent};
use crate::providers::{build_provider, Message};
use std::path::PathBuf;
use tokio::sync::mpsc::UnboundedSender;

// ── Screen / Panel / Permission ───────────────────────────────────────────────

#[derive(Debug, Clone, PartialEq)]
pub enum Screen { Setup, Chat, History }

#[derive(Debug, Clone, PartialEq)]
pub enum Panel { Agents, Chatroom }

#[derive(Debug, Clone, PartialEq)]
pub enum PermissionState {
    None,
    Waiting { agent_id: String, description: String },
}

// ── Setup wizard ─────────────────────────────────────────────────────────────

pub const SETUP_STEPS: &[(&str, &str)] = &[
    ("provider",  "Provider id  (gemini / openrouter / openai / deepseek / groq / anthropic / github / custom):"),
    ("model",     "Model name   (gemini-2.5-flash / gpt-4o / deepseek-chat / llama-3.3-70b-versatile):"),
    ("api_key",   "API key      (will be hidden):"),
    ("label",     "Friendly label  [Enter to skip]:"),
    ("base_url",  "Custom base URL [Enter for default]:"),
];

#[derive(Default)]
pub struct SetupState {
    pub step:   usize,
    pub fields: Vec<String>,
}

// ── Chat message ─────────────────────────────────────────────────────────────

#[derive(Debug, Clone)]
pub struct ChatMsg {
    pub role:    String,
    pub content: String,
}

// ── App ───────────────────────────────────────────────────────────────────────

pub struct App {
    pub config:      Config,
    pub screen:      Screen,
    pub panel:       Panel,
    pub show_panel:  bool,
    pub workdir:     PathBuf,

    // Chat
    pub chat_messages: Vec<ChatMsg>,
    pub conversation:  Vec<Message>,
    pub input:         String,
    pub is_thinking:   bool,
    pub scroll:        u16,

    // Chatroom
    pub chatroom_msgs:   Vec<AgentMessage>,
    pub chatroom_scroll: u16,

    // Status
    pub status: String,

    // Setup
    pub setup: SetupState,

    // Permission dialog
    pub permission:          PermissionState,
    permission_tx_store:     Option<UnboundedSender<bool>>,

    // Cancellation token for current task
    cancel_tx: Option<tokio::sync::oneshot::Sender<()>>,

    // Streaming
    pub streaming_content: String,   // live buffer while streaming
    pub is_streaming:      bool,

    // Progress indicator
    pub progress_phase: String,
    pub progress_step:  u8,
    pub progress_total: u8,

    // Cache + token tracking
    pub cache:        SharedCache,
    pub token_display: String,
    pub prefer_free:  bool,

    // Tick counter for animations
    pub tick: u64,

    // History browser
    pub history_list:    Vec<crate::history::Conversation>,
    pub history_cursor:  usize,

    // Events
    pub event_rx: tokio::sync::mpsc::UnboundedReceiver<OrchestratorEvent>,
    pub event_tx: tokio::sync::mpsc::UnboundedSender<OrchestratorEvent>,
}

impl App {
    pub fn new(config: Config) -> Self {
        let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
        let screen   = if config.apis.is_empty() { Screen::Setup } else { Screen::Chat };
        let workdir  = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
        Self {
            config, screen, panel: Panel::Agents, show_panel: true, workdir,
            chat_messages: Vec::new(), conversation: Vec::new(),
            input: String::new(), is_thinking: false, scroll: 0,
            chatroom_msgs: Vec::new(), chatroom_scroll: 0,
            cache:        new_shared_cache(),
            token_display: String::new(),
            prefer_free:  true,
            streaming_content: String::new(),
            is_streaming:      false,
            progress_phase:    String::new(),
            progress_step:     0,
            progress_total:    0,
            tick: 0,
            status: "Ready — type a message or /help".to_string(),
            setup: SetupState::default(),
            permission: PermissionState::None,
            permission_tx_store: None,
            cancel_tx: None,
            history_list: Vec::new(),
            history_cursor: 0,
            event_rx: rx, event_tx: tx,
        }
    }

    // ── Setup ──────────────────────────────────────────────────────────────────

    pub fn setup_prompt(&self) -> &str {
        SETUP_STEPS.get(self.setup.step).map(|(_, q)| *q).unwrap_or("Done.")
    }

    pub fn setup_advance(&mut self, answer: String) {
        self.setup.fields.push(answer);
        self.setup.step += 1;
        if self.setup.step >= SETUP_STEPS.len() { self.finish_setup(); }
    }

    fn finish_setup(&mut self) {
        let f         = &self.setup.fields;
        let provider  = f.get(0).cloned().unwrap_or_default();
        let model     = f.get(1).cloned().unwrap_or_default();
        let api_key   = f.get(2).cloned().unwrap_or_default();
        let raw_label = f.get(3).cloned().unwrap_or_default();
        let base_url  = f.get(4).cloned().unwrap_or_default();
        let id        = self.config.next_id(&provider);
        let label     = if raw_label.trim().is_empty() { format!("{} #1", provider) } else { raw_label };
        let base_url_opt = if base_url.trim().is_empty() { None } else { Some(base_url) };
        let is_first  = self.config.apis.is_empty();
        let api = ApiConfig {
            id: id.clone(), label, provider, model, api_key,
            base_url: base_url_opt, is_primary: is_first,
        };
        self.config.add_api(api);
        let _ = self.config.save();
        self.screen = Screen::Chat;
        self.set_status(format!("Agent '{}' added.", id));
    }

    // ── Input ──────────────────────────────────────────────────────────────────

    pub fn insert_char(&mut self, c: char) { self.input.push(c); }
    pub fn backspace(&mut self)            { self.input.pop(); }
    pub fn clear_input(&mut self) -> String { std::mem::take(&mut self.input) }

    // ── Submit ────────────────────────────────────────────────────────────────

    pub fn submit(&mut self) {
        if self.permission != PermissionState::None {
            let ans = self.clear_input().trim().to_lowercase();
            self.answer_permission(ans == "y" || ans == "yes");
            return;
        }

        let raw = self.clear_input();
        if raw.trim().is_empty() { return; }
        if raw.starts_with('/') { self.handle_command(raw); return; }

        self.chat_messages.push(ChatMsg { role: "user".into(), content: raw.clone() });
        self.conversation.push(Message::user(&raw));
        self.is_thinking = true;
        self.set_status("⟳ Agents are thinking...");
        self.spawn_orchestrator(raw);
    }

    fn spawn_orchestrator(&mut self, prompt: String) {
        let agents     = self.config.apis.iter().map(|a| build_provider(a)).collect::<Vec<_>>();
        let agents_cfg  = self.config.apis.clone();
        let primary_id  = self.config.primary_api().map(|a| a.id.clone()).unwrap_or_default();
        let cache       = self.cache.clone();
        let prefer_free = self.prefer_free;
        let mode       = self.config.mode.clone();
        let workdir    = self.workdir.clone();
        let tx         = self.event_tx.clone();
        let conv       = self.conversation.clone();

        // Create cancellation channel
        let (cancel_tx, cancel_rx) = tokio::sync::oneshot::channel::<()>();
        self.cancel_tx = Some(cancel_tx);

        tokio::spawn(async move {
            let orch = crate::orchestrator::Orchestrator::new(agents, agents_cfg, primary_id, mode, workdir, cache, tx.clone(), prefer_free);
            tokio::select! {
                _ = orch.run(prompt, conv) => {}
                _ = cancel_rx => {
                    let _ = tx.send(OrchestratorEvent::Error("Task cancelled by user.".to_string()));
                    let _ = tx.send(OrchestratorEvent::Done);
                }
            }
        });
    }

    // ── Cancel task ───────────────────────────────────────────────────────────

    pub fn cancel_task(&mut self) {
        if let Some(tx) = self.cancel_tx.take() {
            let _ = tx.send(());
            self.set_status("Task cancelled.");
        }
    }

    // ── Permission ────────────────────────────────────────────────────────────

    pub fn answer_permission(&mut self, granted: bool) {
        if let Some(tx) = &self.permission_tx_store {
            let _ = tx.send(granted);
        }
        self.notify(if granted { "✅ Approved" } else { "❌ Denied" });
        self.permission          = PermissionState::None;
        self.permission_tx_store = None;
    }

    // ── Poll events ───────────────────────────────────────────────────────────

    pub fn poll_events(&mut self) {
        while let Ok(evt) = self.event_rx.try_recv() {
            match evt {
                OrchestratorEvent::ChatroomMessage(msg) => {
                    self.chatroom_msgs.push(msg);
                    self.chatroom_scroll = self.chatroom_scroll.saturating_add(4);
                }
                OrchestratorEvent::StreamChunk(chunk) => {
                    if !self.is_streaming {
                        self.is_streaming = true;
                        self.streaming_content.clear();
                        // Add a placeholder message that we'll update
                        self.chat_messages.push(ChatMsg { role: "assistant".into(), content: String::new() });
                    }
                    self.streaming_content.push_str(&chunk);
                    // Update the last assistant message in place
                    if let Some(last) = self.chat_messages.iter_mut().rev().find(|m| m.role == "assistant") {
                        last.content = strip_op_tags(&self.streaming_content);
                    }
                    self.scroll = u16::MAX;
                }
                OrchestratorEvent::TokenUpdate { display } => {
                    self.token_display = display;
                }
                OrchestratorEvent::Progress { phase, step, total } => {
                    self.progress_phase = phase;
                    self.progress_step  = step;
                    self.progress_total = total;
                    self.set_status(format!("⟳ {}", self.progress_phase.clone()));
                }
                OrchestratorEvent::FinalResult(text) => {
                    let display = strip_op_tags(&text);
                    if self.is_streaming {
                        // Replace the streaming placeholder with final content
                        if let Some(last) = self.chat_messages.iter_mut().rev().find(|m| m.role == "assistant") {
                            last.content = display;
                        }
                        self.is_streaming = false;
                        self.streaming_content.clear();
                    } else {
                        self.chat_messages.push(ChatMsg { role: "assistant".into(), content: display });
                    }
                    self.conversation.push(Message::assistant(&text));
                    self.scroll = u16::MAX;
                }
                OrchestratorEvent::PermissionRequest { agent_id, description } => {
                    self.permission  = PermissionState::Waiting { agent_id, description };
                    self.panel       = Panel::Chatroom;
                    self.show_panel  = true;
                    self.set_status("⏳ Permission required — type y or n and press Enter");
                }
                OrchestratorEvent::Error(e) => {
                    let short = e.lines().next().unwrap_or(&e).to_string();
                    self.chat_messages.push(ChatMsg { role: "system".into(), content: format!("✗ {}", short) });
                    self.is_thinking = false;
                    self.set_status("Error — see conversation");
                }
                OrchestratorEvent::Done => {
                    if !self.chat_messages.is_empty() {
                        let _ = crate::history::save(&self.chat_messages);
                    }
                    self.is_thinking      = false;
                    self.is_streaming     = false;
                    self.streaming_content.clear();
                    self.progress_phase   = String::new();
                    self.progress_step    = 0;
                    self.progress_total   = 0;
                    self.cancel_tx        = None;
                    self.set_status("Ready");
                }
            }
        }
    }

    // ── History screen ────────────────────────────────────────────────────────

    pub fn open_history(&mut self) {
        self.history_list   = crate::history::list();
        self.history_cursor = 0;
        self.screen         = Screen::History;
    }

    pub fn history_up(&mut self) {
        if self.history_cursor > 0 { self.history_cursor -= 1; }
    }

    pub fn history_down(&mut self) {
        if !self.history_list.is_empty() {
            self.history_cursor = (self.history_cursor + 1).min(self.history_list.len() - 1);
        }
    }

    pub fn history_load_selected(&mut self) {
        if let Some(conv) = self.history_list.get(self.history_cursor) {
            self.chat_messages = conv.messages.iter().map(|m| ChatMsg {
                role:    m.role.clone(),
                content: m.content.clone(),
            }).collect();
            self.conversation = conv.messages.iter()
                .filter(|m| m.role != "system")
                .map(|m| Message { role: m.role.clone(), content: m.content.clone() })
                .collect();
            self.scroll  = u16::MAX;
            self.screen  = Screen::Chat;
            self.notify(format!("Loaded: {}", conv.title));
        }
    }

    pub fn history_delete_selected(&mut self) {
        if let Some(conv) = self.history_list.get(self.history_cursor) {
            let id = conv.id.clone();
            let _  = crate::history::delete(&id);
            self.history_list = crate::history::list();
            if self.history_cursor >= self.history_list.len() && !self.history_list.is_empty() {
                self.history_cursor = self.history_list.len() - 1;
            }
        }
    }

    // ── Commands ──────────────────────────────────────────────────────────────

    fn handle_command(&mut self, raw: String) {
        use commands::Command::*;
        match commands::parse(&raw) {
            Help => {
                self.chat_messages.push(ChatMsg { role: "system".into(), content: commands::help_text().to_string() });
            }
            List => {
                if self.config.apis.is_empty() {
                    self.notify("No agents. Use /add.");
                } else {
                    let lines: Vec<String> = self.config.apis.iter().map(|a| {
                        let s = if a.is_primary { "★" } else { " " };
                        format!("{} {}  {}  [{}]  via {}", s, a.id, a.label, a.model, a.provider)
                    }).collect();
                    self.chat_messages.push(ChatMsg { role: "system".into(), content: lines.join("\n") });
                }
            }
            Add     => { self.setup = SetupState::default(); self.screen = Screen::Setup; }
            Remove { id } => {
                if self.config.remove_api(&id) { let _ = self.config.save(); self.notify(format!("Removed '{}'.", id)); }
                else { self.notify(format!("Agent '{}' not found.", id)); }
            }
            Primary { id } => {
                if self.config.set_primary(&id) { let _ = self.config.save(); self.notify(format!("'{}' is now primary.", id)); }
                else { self.notify(format!("Agent '{}' not found.", id)); }
            }
            SetMode { mode } => {
                if let Some(m) = ConfigMode::from_str(&mode) {
                    let desc = m.description().to_string();
                    self.config.mode = m;
                    let _ = self.config.save();
                    self.notify(format!("Mode → {}", desc));
                } else {
                    self.notify("Usage: /mode plan | safe | max");
                }
            }
            Chatroom => { self.panel = Panel::Chatroom; self.show_panel = true; }
            Agents   => { self.panel = Panel::Agents;   self.show_panel = true; }
            Clear    => {
                self.chat_messages.clear(); self.conversation.clear();
                self.chatroom_msgs.clear(); self.scroll = 0;
                self.notify("Cleared.");
            }
            History => { self.open_history(); }
            Cancel  => { self.cancel_task(); }
            Unknown { raw } => { self.notify(raw); }
        }
    }

    // ── Helpers ───────────────────────────────────────────────────────────────

    pub fn set_status(&mut self, s: impl Into<String>) { self.status = s.into(); }

    pub fn notify(&mut self, msg: impl Into<String>) {
        self.chat_messages.push(ChatMsg { role: "system".into(), content: msg.into() });
    }

    pub fn scroll_up(&mut self)      { self.scroll = self.scroll.saturating_sub(3); }
    pub fn scroll_down(&mut self)    { self.scroll = self.scroll.saturating_add(3); }
    pub fn cr_scroll_up(&mut self)   { self.chatroom_scroll = self.chatroom_scroll.saturating_sub(3); }
    pub fn cr_scroll_down(&mut self) { self.chatroom_scroll = self.chatroom_scroll.saturating_add(3); }
    pub fn toggle_panel(&mut self)   { self.show_panel = !self.show_panel; }
    pub fn switch_panel(&mut self) {
        self.panel = match self.panel { Panel::Agents => Panel::Chatroom, Panel::Chatroom => Panel::Agents };
    }
}

// ── Strip XML tags before display ────────────────────────────────────────────

fn strip_op_tags(text: &str) -> String {
    let mut out = text.to_string();
    // Paired tags
    for (open, close) in &[
        ("<run_command>",    "</run_command>"),
        ("<write_file",      "</write_file>"),
        ("<playwright_run>", "</playwright_run>"),
    ] {
        while let Some(s) = out.find(open) {
            if let Some(e) = out[s..].find(close) {
                out.replace_range(s..s + e + close.len(), "");
            } else { break; }
        }
    }
    // Self-closing tags
    for tag in &["<read_file", "<list_dir", "<web_fetch", "<web_search", "<rss_fetch", "<generate_image"] {
        while let Some(s) = out.find(tag) {
            if let Some(e) = out[s..].find("/>") {
                out.replace_range(s..s + e + "/>".len(), "");
            } else if let Some(e) = out[s..].find('>') {
                out.replace_range(s..s + e + ">".len(), "");
            } else { break; }
        }
    }
    out.lines()
        .filter(|l| {
            !l.starts_with("[Result of ")
            && !l.starts_with("[Failed:")
            && !l.starts_with("[Web result")
            && !l.starts_with("[Web failed")
            && !l.starts_with("[Image generated")
            && !l.starts_with("[Image generation failed")
        })
        .collect::<Vec<_>>()
        .join("\n")
        .trim()
        .to_string()
}
