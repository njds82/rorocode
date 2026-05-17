//! orchestrator.rs — Multi-agent orchestration with:
//!  • Smart model routing (capability-based task assignment)
//!  • Result caching (avoid re-running same sub-tasks)
//!  • Token counting (track usage per session)
//!  • Automatic failover (switch primary if it fails)
//!  • Collaborative task splitting (multiple agents per task)

use crate::browser::{execute as browser_exec, parse_browser_ops};
use crate::cache::{SharedCache, Cache};
use crate::config::Mode;
use crate::executor::{parse_operations, Executor, Operation};
use crate::imagegen::{generate as imagegen_exec, parse_image_ops};
use crate::providers::{Message, Provider};
use crate::router;
use anyhow::Result;
use chrono::{DateTime, Utc};
use std::path::PathBuf;
use std::sync::Arc;
use tokio::sync::mpsc;

// ── Message types ─────────────────────────────────────────────────────────────

#[derive(Debug, Clone, PartialEq)]
pub enum AgentMsgType {
    StatusUpdate,
    TaskAssignment,
    Result,
    FileWrite   { path: String },
    CmdRun      { cmd: String },
    FileRead    { path: String },
    WebFetch    { url: String },
    WebSearch   { query: String },
    ImageGen    { filename: String },
    CacheHit,
    Routed      { reason: String },
    PermissionWaiting,
    PermissionGranted,
    PermissionDenied,
    Error,
    System,
}

#[derive(Debug, Clone)]
pub struct AgentMessage {
    pub agent_id:    String,
    pub agent_label: String,
    pub content:     String,
    pub timestamp:   DateTime<Utc>,
    pub msg_type:    AgentMsgType,
}

impl AgentMessage {
    pub fn type_icon(&self) -> &str {
        match &self.msg_type {
            AgentMsgType::StatusUpdate      => "⟳",
            AgentMsgType::TaskAssignment    => "→",
            AgentMsgType::Result            => "✓",
            AgentMsgType::FileWrite   { .. }=> "📝",
            AgentMsgType::CmdRun      { .. }=> "💻",
            AgentMsgType::FileRead    { .. }=> "📖",
            AgentMsgType::WebFetch    { .. }=> "🌐",
            AgentMsgType::WebSearch   { .. }=> "🔍",
            AgentMsgType::ImageGen    { .. }=> "🎨",
            AgentMsgType::CacheHit          => "⚡",
            AgentMsgType::Routed      { .. }=> "🎯",
            AgentMsgType::PermissionWaiting => "⏳",
            AgentMsgType::PermissionGranted => "✅",
            AgentMsgType::PermissionDenied  => "❌",
            AgentMsgType::Error             => "✗",
            AgentMsgType::System            => "★",
        }
    }
}

// ── Events ────────────────────────────────────────────────────────────────────

#[derive(Debug)]
pub enum OrchestratorEvent {
    ChatroomMessage(AgentMessage),
    StreamChunk(String),
    FinalResult(String),
    PermissionRequest { agent_id: String, description: String },
    Progress { phase: String, step: u8, total: u8 },
    /// Token stats updated
    TokenUpdate { display: String },
    Error(String),
    Done,
}

// ── Orchestrator ──────────────────────────────────────────────────────────────

pub struct Orchestrator {
    pub agents:        Vec<Arc<dyn Provider>>,
    pub agents_cfg:    Vec<crate::config::ApiConfig>,
    pub primary_id:    String,
    pub mode:          Mode,
    pub workdir:       PathBuf,
    pub cache:         SharedCache,
    event_tx:          mpsc::UnboundedSender<OrchestratorEvent>,
    pub permission_rx: Arc<tokio::sync::Mutex<mpsc::UnboundedReceiver<bool>>>,
    pub permission_tx: mpsc::UnboundedSender<bool>,
    prefer_free:       bool,
}

impl Orchestrator {
    pub fn new(
        agents:      Vec<Arc<dyn Provider>>,
        agents_cfg:  Vec<crate::config::ApiConfig>,
        primary_id:  String,
        mode:        Mode,
        workdir:     PathBuf,
        cache:       SharedCache,
        event_tx:    mpsc::UnboundedSender<OrchestratorEvent>,
        prefer_free: bool,
    ) -> Self {
        let (ptx, prx) = mpsc::unbounded_channel();
        Self {
            agents, agents_cfg, primary_id, mode, workdir, cache, event_tx,
            permission_rx: Arc::new(tokio::sync::Mutex::new(prx)),
            permission_tx: ptx,
            prefer_free,
        }
    }

    // ── Internal helpers ──────────────────────────────────────────────────────

    fn primary(&self) -> Option<Arc<dyn Provider>> {
        self.agents.iter().find(|a| a.id() == self.primary_id).cloned()
            .or_else(|| self.agents.first().cloned())
    }

    fn agent_by_id(&self, id: &str) -> Option<Arc<dyn Provider>> {
        self.agents.iter().find(|a| a.id() == id).cloned()
    }

    fn cfg_by_id(&self, id: &str) -> Option<&crate::config::ApiConfig> {
        self.agents_cfg.iter().find(|a| a.id == id)
    }

    fn send(&self, evt: OrchestratorEvent) { let _ = self.event_tx.send(evt); }

    fn chatroom(&self, agent: &Arc<dyn Provider>, content: impl Into<String>, kind: AgentMsgType) {
        let _ = self.event_tx.send(OrchestratorEvent::ChatroomMessage(AgentMessage {
            agent_id: agent.id().to_string(), agent_label: agent.label().to_string(),
            content: content.into(), timestamp: Utc::now(), msg_type: kind,
        }));
    }

    fn sys_chatroom(&self, content: impl Into<String>) {
        let _ = self.event_tx.send(OrchestratorEvent::ChatroomMessage(AgentMessage {
            agent_id: "system".into(), agent_label: "Router".into(),
            content: content.into(), timestamp: Utc::now(),
            msg_type: AgentMsgType::System,
        }));
    }

    async fn send_token_update(&self) {
        let stats = self.cache.lock().await.stats.display_session();
        self.send(OrchestratorEvent::TokenUpdate { display: stats });
    }

    // ── Cached completion ─────────────────────────────────────────────────────

    async fn complete_cached(&self, agent: &Arc<dyn Provider>, msgs: &[Message], is_research: bool) -> Result<String> {
        let msgs_json = serde_json::to_string(msgs).unwrap_or_default();
        let key = Cache::make_key(agent.model(), &msgs_json);

        // Check cache
        {
            let mut cache = self.cache.lock().await;
            if let Some(cached) = cache.get(&key, &msgs_json) {
                return Ok(cached);
            }
        }

        // Run real request
        let result = agent.complete(msgs).await?;

        // Store in cache + record stats
        {
            let mut cache = self.cache.lock().await;
            cache.set(key, result.clone(), is_research);
            cache.record_real_request(&msgs_json, &result);
        }

        self.send_token_update().await;
        Ok(result)
    }

    // ── Route agent for task ──────────────────────────────────────────────────

    /// Find the best agent for a task, falling back to primary if needed.
    fn route_agent(&self, task: &str) -> Arc<dyn Provider> {
        if self.agents.len() <= 1 {
            return self.primary().unwrap_or_else(|| self.agents[0].clone());
        }

        if let Some(best_cfg) = router::best_agent_for(task, &self.agents_cfg, self.prefer_free) {
            if let Some(agent) = self.agent_by_id(&best_cfg.id) {
                let reason = format!("Routing '{}...' → {} ({})", &task[..task.len().min(30)], best_cfg.label, best_cfg.model);
                self.sys_chatroom(reason);
                return agent;
            }
        }

        self.primary().unwrap_or_else(|| self.agents[0].clone())
    }

    // ── Failover ──────────────────────────────────────────────────────────────

    /// Try the given agent; on failure, try others in order of capability.
    async fn complete_with_failover(&self, task_desc: &str, msgs: &[Message], is_research: bool) -> Result<(Arc<dyn Provider>, String)> {
        let ranked = router::rank_agents(task_desc, &self.agents_cfg, self.prefer_free);

        for (cfg, _score) in &ranked {
            if let Some(agent) = self.agent_by_id(&cfg.id) {
                match self.complete_cached(&agent, msgs, is_research).await {
                    Ok(result) => return Ok((agent, result)),
                    Err(e) => {
                        let err_msg = e.to_string();
                        // Detect credit exhausted / quota errors → failover
                        let is_quota = err_msg.contains("429")
                            || err_msg.contains("quota")
                            || err_msg.contains("rate limit")
                            || err_msg.contains("insufficient")
                            || err_msg.contains("exceeded")
                            || err_msg.contains("402");

                        if is_quota {
                            self.sys_chatroom(format!("⚠ {} quota/credit error — trying next agent...", cfg.label));
                            continue;
                        }
                        // Non-quota error: don't try others
                        return Err(e);
                    }
                }
            }
        }

        anyhow::bail!("All agents failed for task: {}", task_desc)
    }

    // ── Main run ──────────────────────────────────────────────────────────────

    pub async fn run(&self, user_prompt: String, conversation: Vec<Message>) {
        if let Err(e) = self.run_inner(user_prompt, conversation).await {
            self.send(OrchestratorEvent::Error(e.to_string()));
        }
        self.send_token_update().await;
        self.send(OrchestratorEvent::Done);
    }

    async fn run_inner(&self, user_prompt: String, conversation: Vec<Message>) -> Result<()> {
        let executor = Executor::new(self.workdir.clone());

        // ── Single agent path ─────────────────────────────────────────────────
        if self.agents.len() == 1 {
            let agent = self.agents[0].clone();
            self.chatroom(&agent, "Received task...", AgentMsgType::StatusUpdate);
            self.send(OrchestratorEvent::Progress { phase: "Thinking...".to_string(), step: 1, total: 2 });

            let mut msgs = self.build_messages(&conversation);
            msgs.push(Message::user(&user_prompt));

            let (stream_tx, mut stream_rx) = tokio::sync::mpsc::unbounded_channel::<String>();
            let etx = self.event_tx.clone();
            tokio::spawn(async move {
                while let Some(chunk) = stream_rx.recv().await {
                    let _ = etx.send(OrchestratorEvent::StreamChunk(chunk));
                }
            });

            let msgs_json = serde_json::to_string(&msgs).unwrap_or_default();
            let key = Cache::make_key(agent.model(), &msgs_json);
            {
                let mut cache = self.cache.lock().await;
                if let Some(cached) = cache.get(&key, &msgs_json) {
                    self.chatroom(&agent, "⚡ Cache hit — returning cached result", AgentMsgType::CacheHit);
                    self.send(OrchestratorEvent::Progress { phase: "Done (cached)".to_string(), step: 2, total: 2 });
                    self.send(OrchestratorEvent::FinalResult(cached));
                    return Ok(());
                }
            }

            let reply = agent.complete_stream(&msgs, stream_tx).await?;
            {
                let mut cache = self.cache.lock().await;
                cache.set(key, reply.clone(), false);
                cache.record_real_request(&msgs_json, &reply);
            }

            self.send(OrchestratorEvent::Progress { phase: "Processing...".to_string(), step: 2, total: 2 });
            let final_reply = self.handle_operations(&reply, &agent, &executor).await;
            self.send(OrchestratorEvent::FinalResult(final_reply));
            return Ok(());
        }

        // ── Multi-agent path ──────────────────────────────────────────────────

        // Show capability summary in chatroom
        self.sys_chatroom(format!(
            "Agent pool ({}):\n{}",
            self.agents.len(),
            router::agents_capability_summary(&self.agents_cfg)
        ));

        let ops_guide = match self.mode {
            Mode::Plan => String::new(),
            _ => "\nAgents may use XML tags: <read_file path=\"p\"/>, <write_file path=\"p\">content</write_file>, <run_command>cmd</run_command>, <list_dir path=\".\"/>, <web_search query=\"q\"/>, <web_fetch url=\"u\"/>, <rss_fetch url=\"u\"/>, <generate_image prompt=\"p\" filename=\"f.png\"/>".to_string(),
        };

        let capability_info = router::agents_capability_summary(&self.agents_cfg);

        let orchestration_prompt = format!(
            r#"You are the primary orchestrator of a multi-agent AI team.
MODE={}
Working dir: {}{}

AVAILABLE AGENTS (with capabilities):
{}

USER REQUEST: "{}"

Your job: analyze the request and decide the optimal strategy:
1. If simple/quick → answer directly (set subtasks=[])
2. If complex → split into subtasks, assign each to the BEST agent based on capabilities
3. Multiple agents can work on different parts simultaneously for efficiency
4. Prefer free/cheaper agents for simple sub-tasks, stronger agents for complex ones

Reply ONLY with valid JSON (no markdown fences):
{{
  "analysis": "brief reasoning",
  "reply": "direct answer if no delegation, else empty",
  "subtasks": [
    {{"agent_id": "id", "task": "specific instruction", "cache_ok": true}}
  ],
  "synthesis_instruction": "how to combine results"
}}

IMPORTANT: Set cache_ok=true for deterministic tasks (research, code generation).
Set cache_ok=false for time-sensitive tasks (news, current data)."#,
            self.mode, self.workdir.display(), ops_guide, capability_info, user_prompt
        );

        self.send(OrchestratorEvent::Progress { phase: "Planning...".to_string(), step: 1, total: 5 });

        // Route the orchestration call itself
        let primary = self.route_agent("orchestration planning delegation analysis");
        self.chatroom(&primary, "Planning with capability-aware routing...", AgentMsgType::StatusUpdate);

        let mut plan_msgs = self.build_messages(&conversation);
        plan_msgs.push(Message::user(&orchestration_prompt));

        // Use failover for the planning step too
        let (_, raw_plan) = self.complete_with_failover("orchestration planning", &plan_msgs, false).await?;

        let clean = raw_plan.trim()
            .trim_start_matches("```json").trim_start_matches("```")
            .trim_end_matches("```").trim();

        let plan: serde_json::Value = serde_json::from_str(clean).unwrap_or_else(|_| {
            serde_json::json!({"analysis": raw_plan, "reply": "", "subtasks": [], "synthesis_instruction": "Return analysis."})
        });

        let reply_direct = plan["reply"].as_str().unwrap_or("").to_string();
        let subtasks     = plan["subtasks"].as_array().cloned().unwrap_or_default();
        let synthesis    = plan["synthesis_instruction"].as_str().unwrap_or("Combine results.").to_string();

        self.send(OrchestratorEvent::Progress {
            phase: format!("Delegating {} task(s)...", subtasks.len()),
            step: 2, total: 5,
        });

        // Direct answer — no delegation needed
        if subtasks.is_empty() {
            let answer = if !reply_direct.trim().is_empty() { reply_direct }
                         else { plan["analysis"].as_str().unwrap_or("").to_string() };
            self.send(OrchestratorEvent::FinalResult(answer));
            return Ok(());
        }

        // Announce task assignments
        for st in &subtasks {
            let aid  = st["agent_id"].as_str().unwrap_or("?");
            let task = st["task"].as_str().unwrap_or("?");

            // Smart re-routing: override if a better agent is available
            let actual_id = if let Some(cfg) = self.cfg_by_id(aid) {
                cfg.id.clone()
            } else {
                // Agent not found → route to best available
                router::best_agent_for(task, &self.agents_cfg, self.prefer_free)
                    .map(|a| a.id.clone())
                    .unwrap_or_else(|| self.primary_id.clone())
            };

            if let Some(agent) = self.agent_by_id(&actual_id) {
                let icon = if actual_id != aid { "🎯 Re-routed" } else { "→" };
                let _ = self.event_tx.send(OrchestratorEvent::ChatroomMessage(AgentMessage {
                    agent_id: agent.id().to_string(), agent_label: agent.label().to_string(),
                    content: format!("{} Task: {}", icon, &task[..task.len().min(80)]),
                    timestamp: Utc::now(), msg_type: AgentMsgType::TaskAssignment,
                }));
            }
        }

        // Execute sub-tasks sequentially (safe for permission flow)
        let mut sub_results: Vec<(String, String)> = Vec::new();
        let total_tasks = subtasks.len() as u8;

        for (i, st) in subtasks.iter().enumerate() {
            let aid   = st["agent_id"].as_str().unwrap_or("").to_string();
            let task  = st["task"].as_str().unwrap_or("").to_string();
            let cache_ok = st["cache_ok"].as_bool().unwrap_or(true);

            self.send(OrchestratorEvent::Progress {
                phase: format!("Task {}/{}", i + 1, total_tasks),
                step: 2 + i as u8, total: 5,
            });

            // Build messages for this sub-task
            let mut sub_msgs = self.build_messages(&[]);
            sub_msgs.push(Message::user(&task));

            // Check cache first
            let msgs_json = serde_json::to_string(&sub_msgs).unwrap_or_default();

            // Determine actual agent (with smart routing override)
            let actual_id = router::best_agent_for(&task, &self.agents_cfg, self.prefer_free)
                .map(|a| a.id.clone())
                .unwrap_or(aid.clone());

            if let Some(agent) = self.agent_by_id(&actual_id) {
                let key = Cache::make_key(agent.model(), &msgs_json);

                // Check cache
                let cached = if cache_ok {
                    let mut cache = self.cache.lock().await;
                    cache.get(&key, &msgs_json)
                } else { None };

                if let Some(result) = cached {
                    self.chatroom(&agent, format!("⚡ Cache hit for: {}", &task[..task.len().min(40)]), AgentMsgType::CacheHit);
                    sub_results.push((actual_id, result));
                } else {
                    self.chatroom(&agent, "Working...", AgentMsgType::StatusUpdate);
                    let is_research = task.to_lowercase().contains("search") || task.to_lowercase().contains("research");

                    match self.complete_with_failover(&task, &sub_msgs, is_research).await {
                        Ok((used_agent, result)) => {
                            if cache_ok {
                                let mut cache = self.cache.lock().await;
                                let result_key = Cache::make_key(used_agent.model(), &msgs_json);
                                cache.set(result_key, result.clone(), is_research);
                            }
                            let processed = self.handle_operations(&result, &agent, &executor).await;
                            self.chatroom(&agent, &processed[..processed.len().min(200)], AgentMsgType::Result);
                            sub_results.push((actual_id, processed));
                        }
                        Err(e) => {
                            let msg = format!("Error: {}", e);
                            self.chatroom(&agent, &msg, AgentMsgType::Error);
                            sub_results.push((actual_id, msg));
                        }
                    }
                }
            }
        }

        // Synthesise
        self.send(OrchestratorEvent::Progress { phase: "Synthesising...".to_string(), step: 4, total: 5 });

        let results_block = sub_results.iter()
            .map(|(id, r)| format!("[Agent {}]\n{}", id, r))
            .collect::<Vec<_>>().join("\n\n---\n\n");

        let synth_prompt = format!(
            "{}\n\nSub-agent results:\n{}\n\nOriginal request: {}",
            synthesis, results_block, user_prompt
        );

        let (stream_tx2, mut stream_rx2) = tokio::sync::mpsc::unbounded_channel::<String>();
        let etx2 = self.event_tx.clone();
        tokio::spawn(async move {
            while let Some(chunk) = stream_rx2.recv().await {
                let _ = etx2.send(OrchestratorEvent::StreamChunk(chunk));
            }
        });

        // Route synthesis to best reasoning agent
        let synth_agent = self.route_agent("synthesize combine results reasoning analysis");
        let mut synth_msgs = self.build_messages(&conversation);
        synth_msgs.push(Message::user(&synth_prompt));

        let final_answer = synth_agent.complete_stream(&synth_msgs, stream_tx2).await?;

        {
            let msgs_json = serde_json::to_string(&synth_msgs).unwrap_or_default();
            let mut cache = self.cache.lock().await;
            cache.record_real_request(&msgs_json, &final_answer);
        }

        self.send(OrchestratorEvent::Progress { phase: "Done ✓".to_string(), step: 5, total: 5 });
        let final_processed = self.handle_operations(&final_answer, &synth_agent, &executor).await;
        self.send(OrchestratorEvent::FinalResult(final_processed));
        Ok(())
    }

    // ── Operation execution ───────────────────────────────────────────────────

    async fn handle_operations(&self, reply: &str, agent: &Arc<dyn Provider>, executor: &Executor) -> String {
        let mut augmented = reply.to_string();

        // File operations
        for op in &parse_operations(reply) {
            let desc = op.description();
            if self.check_permission(agent, &desc).await {
                match executor.execute(op).await {
                    Ok(result) => {
                        let kind = match op {
                            Operation::WriteFile { path, .. } | Operation::AppendFile { path, .. } =>
                                AgentMsgType::FileWrite { path: path.clone() },
                            Operation::ReadFile { path } | Operation::ListDir { path } =>
                                AgentMsgType::FileRead { path: path.clone() },
                            Operation::RunCommand { cmd } =>
                                AgentMsgType::CmdRun { cmd: cmd.clone() },
                        };
                        self.chatroom(agent, format!("✓ {}", &result[..result.len().min(200)]), kind);
                        augmented.push_str(&format!("\n\n[Result of {}]\n{}", desc, result));
                    }
                    Err(e) => {
                        self.chatroom(agent, format!("✗ {}", e), AgentMsgType::Error);
                        augmented.push_str(&format!("\n\n[Failed: {}]", e));
                    }
                }
            }
        }

        // Browser operations
        for op in &parse_browser_ops(reply) {
            let desc = op.description();
            if self.check_permission(agent, &desc).await {
                let kind = match op {
                    crate::browser::BrowserOp::Fetch { url }    => AgentMsgType::WebFetch  { url: url.clone() },
                    crate::browser::BrowserOp::Search { query,..}=> AgentMsgType::WebSearch { query: query.clone() },
                    _                                             => AgentMsgType::StatusUpdate,
                };
                self.chatroom(agent, format!("🌐 {}", desc), kind);
                match browser_exec(op).await {
                    Ok(result) => {
                        self.chatroom(agent, format!("✓ {}", &result[..result.len().min(200)]), AgentMsgType::Result);
                        augmented.push_str(&format!("\n\n[Web result for {}]\n{}", desc, result));
                    }
                    Err(e) => {
                        self.chatroom(agent, format!("✗ {}", e), AgentMsgType::Error);
                        augmented.push_str(&format!("\n\n[Web failed: {}]", e));
                    }
                }
            }
        }

        // Image generation
        for req in &parse_image_ops(reply) {
            let desc = req.description();
            if self.check_permission(agent, &desc).await {
                self.chatroom(agent, format!("🎨 {}", desc), AgentMsgType::ImageGen { filename: req.filename.clone() });
                match imagegen_exec(req, &self.agents_cfg, &self.workdir).await {
                    Ok(result) => {
                        self.chatroom(agent, result.clone(), AgentMsgType::Result);
                        augmented.push_str(&format!("\n\n[Image: {}]", result));
                    }
                    Err(e) => {
                        self.chatroom(agent, format!("✗ {}", e), AgentMsgType::Error);
                    }
                }
            }
        }

        augmented
    }

    async fn check_permission(&self, agent: &Arc<dyn Provider>, desc: &str) -> bool {
        match self.mode {
            Mode::Plan => false,
            Mode::Max  => true,
            Mode::Safe => {
                self.chatroom(agent, format!("Permission: {}", desc), AgentMsgType::PermissionWaiting);
                self.send(OrchestratorEvent::PermissionRequest {
                    agent_id: agent.id().to_string(), description: desc.to_string(),
                });
                tokio::time::timeout(
                    std::time::Duration::from_secs(60),
                    async { let mut rx = self.permission_rx.lock().await; rx.recv().await.unwrap_or(false) }
                ).await.unwrap_or(false)
            }
        }
    }

    fn build_messages(&self, conversation: &[Message]) -> Vec<Message> {
        let mut msgs = vec![Message::system(self.system_prompt())];
        // Trim conversation to last 20 messages to save tokens
        let trimmed = if conversation.len() > 20 {
            &conversation[conversation.len() - 20..]
        } else {
            conversation
        };
        msgs.extend_from_slice(trimmed);
        msgs
    }

    fn system_prompt(&self) -> String {
        let tools = match self.mode {
            Mode::Plan => String::new(),
            _ => format!(
                r#"
Working directory: {}

FILE:    <read_file path="p"/>  <write_file path="p">content</write_file>
         <run_command>cmd</run_command>  <list_dir path="."/>
WEB:     <web_search query="q" engine="ddg"/>  <web_fetch url="u"/>  <rss_fetch url="u"/>
IMAGE:   <generate_image prompt="p" model="dall-e-3" size="1024x1024" filename="out.png"/>"#,
                self.workdir.display()
            ),
        };
        match self.mode {
            Mode::Plan => "PLAN mode: analysis only, no tool execution.".to_string(),
            Mode::Safe => format!("SAFE mode: propose tool operations, user approves each.{}", tools),
            Mode::Max  => format!("MAX mode: full tool access.{}", tools),
        }
    }
}
