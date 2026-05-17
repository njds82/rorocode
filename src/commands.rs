#[derive(Debug, Clone)]
pub enum Command {
    Help,
    List,
    Add,
    Remove  { id: String },
    Primary { id: String },
    SetMode { mode: String },
    Chatroom,
    Agents,
    Clear,
    History,
    Cancel,
    Unknown { raw: String },
}

pub fn parse(input: &str) -> Command {
    let trimmed = input.trim();
    if !trimmed.starts_with('/') {
        return Command::Unknown { raw: trimmed.to_string() };
    }
    let body  = &trimmed[1..];
    let mut p = body.splitn(2, char::is_whitespace);
    let cmd   = p.next().unwrap_or("").to_lowercase();
    let rest  = p.next().unwrap_or("").trim().to_string();

    match cmd.as_str() {
        "help"    | "h"   => Command::Help,
        "list"    | "ls"  => Command::List,
        "add"             => Command::Add,
        "remove"  | "rm"  => {
            if rest.is_empty() { Command::Unknown { raw: "/remove requires an id".to_string() } }
            else { Command::Remove { id: rest } }
        }
        "primary" | "p"   => {
            if rest.is_empty() { Command::Unknown { raw: "/primary requires an id".to_string() } }
            else { Command::Primary { id: rest } }
        }
        "mode"    | "m"   => {
            if rest.is_empty() { Command::Unknown { raw: "/mode requires: plan | safe | max".to_string() } }
            else { Command::SetMode { mode: rest } }
        }
        "chatroom"| "cr"  => Command::Chatroom,
        "agents"  | "ag"  => Command::Agents,
        "clear"   | "c"   => Command::Clear,
        "history" | "hist"=> Command::History,
        "cancel"  | "stop"=> Command::Cancel,
        _ => Command::Unknown { raw: format!("Unknown command: /{}", cmd) },
    }
}

pub fn help_text() -> &'static str {
    r#"────────────────────────────────────────
 rorocode — commands
────────────────────────────────────────
 /add               Add a new API / agent
 /remove <id>       Remove an agent
 /primary <id>      Set the primary orchestrator
 /list              List all agents
 /mode <plan|safe|max>  Change operating mode
 /chatroom          Show agent chatroom panel
 /agents            Show agents panel
 /clear             Clear conversation
 /history           Browse saved conversations
 /cancel            Cancel current task (or Ctrl+X)
 /help              Show this help
────────────────────────────────────────
 Available tools (use in messages):
   Web:    web_fetch, web_search, rss_fetch, playwright_run
   Image:  generate_image (dall-e-3, flux-schnell, imagen-3...)
   Files:  read_file, write_file, run_command, list_dir
────────────────────────────────────────
 Keyboard shortcuts:
   Ctrl+X  Cancel running task
   F2      Toggle side panel
   Tab     Switch Agents ↔ Chatroom
   F3/F4   Scroll chatroom
   ↑↓      Scroll conversation
────────────────────────────────────────
 Modes:
   plan  — agents plan only, no file/terminal access
   safe  — ask permission before any file/terminal op
   max   — full access inside the working directory
────────────────────────────────────────"#
}
