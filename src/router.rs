//! router.rs — Smart model routing + capability scoring
//!
//! Each model gets scored on multiple dimensions:
//!   - reasoning    (complex logic, math, coding)
//!   - knowledge    (general facts, research)
//!   - creative     (writing, image prompts)
//!   - speed        (response latency)
//!   - context      (how much it can handle)
//!   - cost_tier    (0=free, 1=cheap, 2=mid, 3=expensive)
//!
//! The router classifies the task then picks the best-fit agent.

use crate::config::ApiConfig;

// ── Model capability profile ──────────────────────────────────────────────────

#[derive(Debug, Clone)]
pub struct ModelProfile {
    pub model_pattern: &'static str, // substring to match in model name
    pub reasoning:     u8,  // 0-10
    pub knowledge:     u8,
    pub creative:      u8,
    pub speed:         u8,
    pub context_k:     u32, // context window in thousands of tokens
    pub cost_tier:     u8,  // 0=free 1=cheap 2=mid 3=expensive
    pub strengths:     &'static [TaskKind], // what it's best for
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum TaskKind {
    Reasoning,   // logic, math, code review, debugging
    Coding,      // write code, refactor
    Research,    // web search, summarise, knowledge
    Creative,    // writing, image prompts, brainstorming
    Quick,       // short answers, simple questions
    LongContext, // handle big files or conversations
    Security,    // cybersecurity tasks
}

// ── Model catalogue ───────────────────────────────────────────────────────────

pub const MODEL_PROFILES: &[ModelProfile] = &[
    // ── Gemini family ─────────────────────────────────
    ModelProfile {
        model_pattern: "gemini-2.5-pro",
        reasoning: 10, knowledge: 9, creative: 8, speed: 5, context_k: 1000, cost_tier: 2,
        strengths: &[TaskKind::Reasoning, TaskKind::LongContext, TaskKind::Research],
    },
    ModelProfile {
        model_pattern: "gemini-2.5-flash",
        reasoning: 8, knowledge: 8, creative: 7, speed: 9, context_k: 1000, cost_tier: 0,
        strengths: &[TaskKind::Quick, TaskKind::Research, TaskKind::LongContext],
    },
    ModelProfile {
        model_pattern: "gemini-2.0-flash",
        reasoning: 7, knowledge: 8, creative: 7, speed: 10, context_k: 1000, cost_tier: 0,
        strengths: &[TaskKind::Quick, TaskKind::Research],
    },
    ModelProfile {
        model_pattern: "gemini-1.5-flash",
        reasoning: 6, knowledge: 7, creative: 6, speed: 10, context_k: 1000, cost_tier: 0,
        strengths: &[TaskKind::Quick],
    },
    // ── OpenAI ────────────────────────────────────────
    ModelProfile {
        model_pattern: "gpt-4o",
        reasoning: 9, knowledge: 9, creative: 9, speed: 7, context_k: 128, cost_tier: 3,
        strengths: &[TaskKind::Reasoning, TaskKind::Coding, TaskKind::Creative],
    },
    ModelProfile {
        model_pattern: "gpt-4.1",
        reasoning: 10, knowledge: 9, creative: 9, speed: 6, context_k: 1000, cost_tier: 3,
        strengths: &[TaskKind::Reasoning, TaskKind::Coding, TaskKind::LongContext],
    },
    ModelProfile {
        model_pattern: "gpt-4o-mini",
        reasoning: 7, knowledge: 7, creative: 7, speed: 10, context_k: 128, cost_tier: 1,
        strengths: &[TaskKind::Quick, TaskKind::Creative],
    },
    ModelProfile {
        model_pattern: "o3",
        reasoning: 10, knowledge: 8, creative: 7, speed: 3, context_k: 200, cost_tier: 3,
        strengths: &[TaskKind::Reasoning, TaskKind::Security],
    },
    // ── Anthropic ─────────────────────────────────────
    ModelProfile {
        model_pattern: "claude-opus",
        reasoning: 10, knowledge: 9, creative: 10, speed: 4, context_k: 200, cost_tier: 3,
        strengths: &[TaskKind::Reasoning, TaskKind::Creative, TaskKind::Coding],
    },
    ModelProfile {
        model_pattern: "claude-sonnet",
        reasoning: 9, knowledge: 9, creative: 9, speed: 7, context_k: 200, cost_tier: 2,
        strengths: &[TaskKind::Coding, TaskKind::Research, TaskKind::Creative],
    },
    ModelProfile {
        model_pattern: "claude-haiku",
        reasoning: 7, knowledge: 7, creative: 8, speed: 10, context_k: 200, cost_tier: 1,
        strengths: &[TaskKind::Quick, TaskKind::Creative],
    },
    // ── DeepSeek ──────────────────────────────────────
    ModelProfile {
        model_pattern: "deepseek-r1",
        reasoning: 10, knowledge: 8, creative: 6, speed: 4, context_k: 64, cost_tier: 1,
        strengths: &[TaskKind::Reasoning, TaskKind::Coding, TaskKind::Security],
    },
    ModelProfile {
        model_pattern: "deepseek-chat",
        reasoning: 8, knowledge: 8, creative: 6, speed: 7, context_k: 64, cost_tier: 0,
        strengths: &[TaskKind::Coding, TaskKind::Research],
    },
    // ── Groq / Llama ──────────────────────────────────
    ModelProfile {
        model_pattern: "llama-4",
        reasoning: 8, knowledge: 8, creative: 7, speed: 10, context_k: 128, cost_tier: 0,
        strengths: &[TaskKind::Quick, TaskKind::Research, TaskKind::Coding],
    },
    ModelProfile {
        model_pattern: "llama-3.3",
        reasoning: 7, knowledge: 7, creative: 7, speed: 10, context_k: 128, cost_tier: 0,
        strengths: &[TaskKind::Quick, TaskKind::Coding],
    },
    // ── Qwen ──────────────────────────────────────────
    ModelProfile {
        model_pattern: "qwen",
        reasoning: 8, knowledge: 7, creative: 6, speed: 8, context_k: 128, cost_tier: 0,
        strengths: &[TaskKind::Coding, TaskKind::Reasoning],
    },
    // ── Mistral ───────────────────────────────────────
    ModelProfile {
        model_pattern: "mistral",
        reasoning: 7, knowledge: 7, creative: 7, speed: 9, context_k: 128, cost_tier: 1,
        strengths: &[TaskKind::Coding, TaskKind::Quick],
    },
    // ── Grok ──────────────────────────────────────────
    ModelProfile {
        model_pattern: "grok",
        reasoning: 8, knowledge: 9, creative: 8, speed: 7, context_k: 128, cost_tier: 2,
        strengths: &[TaskKind::Research, TaskKind::Creative, TaskKind::Reasoning],
    },
    // ── Perplexity (search-augmented) ─────────────────
    ModelProfile {
        model_pattern: "sonar",
        reasoning: 7, knowledge: 10, creative: 5, speed: 8, context_k: 128, cost_tier: 1,
        strengths: &[TaskKind::Research],
    },
];

fn profile_for(model: &str) -> Option<&'static ModelProfile> {
    let m = model.to_lowercase();
    MODEL_PROFILES.iter().find(|p| m.contains(p.model_pattern))
}

// ── Task classifier ───────────────────────────────────────────────────────────

pub fn classify_task(task: &str) -> Vec<TaskKind> {
    let t = task.to_lowercase();
    let mut kinds = Vec::new();

    // Keywords → task kinds
    let coding_kw   = ["code", "function", "class", "bug", "refactor", "implement", "script", "program", "debug", "compile", "rust", "python", "javascript", "write a"];
    let reasoning_kw = ["analyze", "logic", "math", "calculate", "solve", "proof", "reason", "explain why", "step by step", "evaluate", "compare"];
    let research_kw  = ["search", "find", "research", "news", "latest", "what is", "who is", "when", "where", "summarize", "summarise", "fetch", "read"];
    let creative_kw  = ["write", "story", "poem", "creative", "imagine", "generate", "design", "prompt", "essay", "blog", "article", "draft"];
    let security_kw  = ["security", "vulnerability", "exploit", "pentest", "ctf", "hack", "malware", "reverse", "audit", "scan"];
    let long_kw      = ["all files", "entire codebase", "full project", "everything in", "all of the"];

    if coding_kw.iter().any(|k| t.contains(k))   { kinds.push(TaskKind::Coding); }
    if reasoning_kw.iter().any(|k| t.contains(k)) { kinds.push(TaskKind::Reasoning); }
    if research_kw.iter().any(|k| t.contains(k))  { kinds.push(TaskKind::Research); }
    if creative_kw.iter().any(|k| t.contains(k))  { kinds.push(TaskKind::Creative); }
    if security_kw.iter().any(|k| t.contains(k))  { kinds.push(TaskKind::Security); }
    if long_kw.iter().any(|k| t.contains(k))      { kinds.push(TaskKind::LongContext); }

    // Default
    if kinds.is_empty() {
        if t.len() < 80 { kinds.push(TaskKind::Quick); }
        else { kinds.push(TaskKind::Research); }
    }
    kinds
}

// ── Scorer ────────────────────────────────────────────────────────────────────

fn score_agent(api: &ApiConfig, task_kinds: &[TaskKind], prefer_free: bool) -> i32 {
    let profile = match profile_for(&api.model) {
        Some(p) => p,
        None    => return 50, // unknown model: neutral score
    };

    let mut score: i32 = 0;

    // Strength match: +30 per matching strength
    for kind in task_kinds {
        if profile.strengths.contains(kind) {
            score += 30;
        }
    }

    // Dimension scoring based on task needs
    for kind in task_kinds {
        score += match kind {
            TaskKind::Reasoning   => profile.reasoning as i32 * 3,
            TaskKind::Coding      => (profile.reasoning as i32 + profile.knowledge as i32) / 2 * 2,
            TaskKind::Research    => profile.knowledge as i32 * 3,
            TaskKind::Creative    => profile.creative as i32 * 3,
            TaskKind::Quick       => profile.speed as i32 * 3,
            TaskKind::LongContext => (profile.context_k / 100) as i32 * 5,
            TaskKind::Security    => (profile.reasoning as i32 + profile.knowledge as i32) * 2,
        };
    }

    // Cost preference
    if prefer_free {
        score += match profile.cost_tier {
            0 => 50,  // free: big bonus
            1 => 20,
            2 => 0,
            _ => -20, // expensive: penalty
        };
    }

    score
}

// ── Public API ────────────────────────────────────────────────────────────────

/// Pick the single best agent for a task from the available pool.
pub fn best_agent_for<'a>(task: &str, agents: &'a [ApiConfig], prefer_free: bool) -> Option<&'a ApiConfig> {
    let kinds = classify_task(task);
    agents.iter()
        .max_by_key(|a| score_agent(a, &kinds, prefer_free))
}

/// Return a ranked list of agents for a task, best first.
pub fn rank_agents<'a>(task: &str, agents: &'a [ApiConfig], prefer_free: bool) -> Vec<(&'a ApiConfig, i32)> {
    let kinds = classify_task(task);
    let mut ranked: Vec<_> = agents.iter()
        .map(|a| (a, score_agent(a, &kinds, prefer_free)))
        .collect();
    ranked.sort_by(|a, b| b.1.cmp(&a.1));
    ranked
}

/// Decompose a multi-task request into subtasks, each assigned to the best agent.
/// Returns list of (agent_id, task_description) pairs.
pub fn assign_subtasks<'a>(
    subtasks:    &[(String, String)], // (task_text, suggested_agent_id)
    agents:      &'a [ApiConfig],
    prefer_free: bool,
) -> Vec<(String, String)> {  // (agent_id, task)
    subtasks.iter().map(|(task, suggested_id)| {
        // If the suggested agent exists and is capable, use it
        if agents.iter().any(|a| &a.id == suggested_id) {
            return (suggested_id.clone(), task.clone());
        }
        // Otherwise route to the best available agent
        let best = best_agent_for(task, agents, prefer_free)
            .map(|a| a.id.clone())
            .unwrap_or_else(|| agents.first().map(|a| a.id.clone()).unwrap_or_default());
        (best, task.clone())
    }).collect()
}

/// Generate a human-readable capability summary for agents (used in orchestration prompt).
pub fn agents_capability_summary(agents: &[ApiConfig]) -> String {
    agents.iter().map(|a| {
        let profile = profile_for(&a.model);
        let strengths = profile.map(|p| {
            p.strengths.iter().map(|s| format!("{:?}", s)).collect::<Vec<_>>().join(", ")
        }).unwrap_or_else(|| "general".to_string());
        let cost = profile.map(|p| match p.cost_tier {
            0 => "free", 1 => "cheap", 2 => "mid-cost", _ => "expensive"
        }).unwrap_or("unknown");
        let ctx = profile.map(|p| format!("{}k ctx", p.context_k)).unwrap_or_default();

        format!(
            "  • id={} | model={} | provider={} | strengths=[{}] | cost={} | {}",
            a.id, a.model, a.provider, strengths, cost, ctx
        )
    }).collect::<Vec<_>>().join("\n")
}
