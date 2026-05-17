# rorocode 🤖

**Multi-agent AI terminal orchestration tool**  
Mix Gemini, OpenAI, Claude, DeepSeek, Groq and 100+ providers in one collaborative team — for free.

---

## Features

- **Multi-agent team** — multiple APIs of the same or different models work as a coordinated team
- **Virtual chatroom** — agents communicate with each other, announce tasks and results
- **Smart delegation** — primary agent splits tasks based on prompt type and available models
- **3 operating modes** — Plan / Safe / Max
- **100+ API providers** — via OpenAI-compatible format, Gemini API, and Anthropic API
- **Slash commands** — `/add`, `/remove`, `/primary`, `/mode`, `/list`, `/chatroom`
- **Arch Linux / AUR ready** — written in Rust

---

## Installation

### Arch Linux (recommended)
```bash
# Build from source
git clone https://github.com/yourusername/rorocode
cd rorocode
cargo build --release
sudo cp target/release/rorocode /usr/local/bin/

# Or via AUR (after publishing)
paru -S rorocode
```

### Other Linux / macOS
```bash
cargo install --path .
```

---

## First Run

```bash
rorocode
```

A setup wizard will guide you through adding your first API. You need at least one API key from any of the supported providers.

### Free API sources

| Provider | Free tier | How to get key |
|---|---|---|
| **OpenRouter** | ✅ Many free models | openrouter.ai → Keys |
| **Google Gemini** | ✅ 1000 req/day | aistudio.google.com → Get API Key |
| **Groq** | ✅ Fast & free | console.groq.com |
| **GitHub Models** | ✅ GPT-4o free | github.com/marketplace/models |
| **xAI (Grok)** | ✅ $25 free credit | console.x.ai |

---

## Usage

### Keyboard shortcuts

| Key | Action |
|---|---|
| `Enter` | Send message |
| `Tab` | Switch between Agents / Chatroom panel |
| `F1` | Show help |
| `F2` | Toggle side panel |
| `↑ ↓` | Scroll conversation |
| `F3 F4` | Scroll chatroom |
| `Ctrl+C` | Quit |

### Slash commands

```
/add                   Add a new API/agent (launches wizard)
/remove <id>           Remove an agent
/primary <id>          Set primary (orchestrator) agent
/list                  List all agents
/mode plan|safe|max    Change operating mode
/chatroom              Switch to chatroom panel
/agents                Switch to agents panel
/clear                 Clear conversation
/help                  Show help
```

---

## Operating Modes

### 📋 Plan
Agents plan and analyse only. No file writes or terminal commands are executed.  
Best for: brainstorming, code review, architecture discussions.

### 🔒 Safe (default)
Agents work normally but must describe any file/terminal operation and wait for your approval before executing.  
Best for: everyday coding, research, general tasks.

### ⚡ Max
Agents have full access to files and the terminal **within the directory rorocode was opened from**.  
Best for: autonomous coding, automation, cybersecurity tasks.

---

## Example: Building a multi-agent team for free

```
Step 1 — Add Gemini as primary (free via Google AI Studio):
  provider: gemini
  model:    gemini-2.5-pro
  api_key:  AIza...
  label:    Gemini Primary

Step 2 — Add OpenRouter free model as sub-agent:
  /add
  provider: openrouter
  model:    meta-llama/llama-4-maverick:free
  api_key:  sk-or-...
  label:    Llama Researcher

Step 3 — Add another Groq agent:
  /add
  provider: groq
  model:    llama-3.3-70b-versatile
  api_key:  gsk_...
  label:    Groq Debugger

Step 4 — Set Gemini as primary orchestrator:
  /primary gemini-1

Step 5 — Set mode:
  /mode safe

Now send any message — Gemini will coordinate Llama and Groq as sub-agents!
```

---

## Config file

`~/.config/rorocode/config.toml` — auto-managed, you rarely need to touch it.

---

## License

MIT
# rorocode
# rorocode
