//! ui.rs — Enhanced UI/UX for rorocode
//!
//! Improvements:
//!  • New dark theme with better contrast (Nord-inspired palette)
//!  • Better layout — topbar split into sections, wider conversation area
//!  • Syntax highlighting for code blocks in messages
//!  • Animated progress indicator while thinking (spinner frames in app state)
//!  • Beautiful error messages (icon + colored box, not raw JSON)
//!  • Richer chatroom — color-coded per event type, icons, truncation
//!  • Keyboard shortcut bar in status line
//!  • Permission dialog with styled yes/no buttons
//!  • Welcome screen with quick-start tips

use crate::app::{App, Panel, PermissionState, Screen, SETUP_STEPS};
use crate::orchestrator::AgentMsgType;
use ratatui::{
    layout::{Constraint, Direction, Layout, Rect},
    style::{Color, Modifier, Style},
    text::{Line, Span, Text},
    widgets::{Block, Borders, Clear, List, ListItem, Paragraph, Wrap},
    Frame,
};

// ── Nord-inspired palette ────────────────────────────────────────────────────
//  Polar Night  (backgrounds)
const BG0: Color = Color::Rgb( 18,  20,  30); // deepest bg
const BG1: Color = Color::Rgb( 24,  26,  38); // panel bg
const BG2: Color = Color::Rgb( 32,  35,  50); // subtle highlight

//  Snow Storm   (text)
const FG0: Color = Color::Rgb(236, 239, 244); // bright text
const FG1: Color = Color::Rgb(180, 185, 200); // normal text
const FG2: Color = Color::Rgb(100, 105, 130); // dimmed text

//  Frost        (accents)
const FROST1: Color = Color::Rgb(143, 188, 187); // teal
const FROST2: Color = Color::Rgb(136, 192, 208); // light blue  ← primary
const FROST3: Color = Color::Rgb(129, 161, 193); // blue
const FROST4: Color = Color::Rgb(100, 130, 180); // dark blue

//  Aurora       (semantic)
const RED:    Color = Color::Rgb(191,  97,  97); // error
const ORANGE: Color = Color::Rgb(208, 135, 112); // warning / cmd
const YELLOW: Color = Color::Rgb(235, 203, 139); // user / file-write
const GREEN:  Color = Color::Rgb(163, 190, 140); // success / assistant
const PURPLE: Color = Color::Rgb(180, 142, 173); // chatroom / system

// ── Spinner frames ───────────────────────────────────────────────────────────
const SPINNER: &[&str] = &["⠋","⠙","⠹","⠸","⠼","⠴","⠦","⠧","⠇","⠏"];

fn spinner(tick: u64) -> &'static str {
    SPINNER[(tick as usize) % SPINNER.len()]
}

// ── Entry ────────────────────────────────────────────────────────────────────

pub fn render(f: &mut Frame, app: &App) {
    f.render_widget(
        Paragraph::new("").style(Style::default().bg(BG0)),
        f.area(),
    );
    match app.screen {
        Screen::Setup    => render_setup(f, app),
        Screen::Chat     => render_chat(f, app),
        Screen::History  => render_history(f, app),
    }
}

// ─────────────────────────────────────────────────────────────────────────────
//  SETUP SCREEN
// ─────────────────────────────────────────────────────────────────────────────

fn render_setup(f: &mut Frame, app: &App) {
    let area = f.area();
    let rows = Layout::default().direction(Direction::Vertical)
        .constraints([
            Constraint::Length(4),  // header
            Constraint::Min(8),     // body
            Constraint::Length(3),  // input
            Constraint::Length(1),  // hint
        ])
        .split(area);

    // ── Header ───────────────────────────────────────────────────────
    let total = SETUP_STEPS.len();
    let done  = app.setup.fields.len().min(total);
    let bar: String = (0..total).map(|i| {
        if i < done { "█" } else if i == done { "▒" } else { "░" }
    }).collect();

    let header_lines = vec![
        Line::from(vec![
            Span::styled(" ◈ rorocode", Style::default().fg(FROST2).add_modifier(Modifier::BOLD)),
            Span::styled(" — first run setup", Style::default().fg(FG2)),
        ]),
        Line::from(vec![
            Span::styled(format!("  {} ", bar), Style::default().fg(FROST1)),
            Span::styled(format!("step {}/{}", done + 1, total), Style::default().fg(FG2)),
        ]),
    ];
    f.render_widget(
        Paragraph::new(Text::from(header_lines))
            .block(Block::default().borders(Borders::BOTTOM).border_style(Style::default().fg(BG2)))
            .style(Style::default().bg(BG0)),
        rows[0],
    );

    // ── Body ─────────────────────────────────────────────────────────
    let cols = Layout::default().direction(Direction::Horizontal)
        .constraints([Constraint::Percentage(45), Constraint::Percentage(55)])
        .split(rows[1]);

    // Left: provider catalogue
    let items: Vec<ListItem> = crate::config::PROVIDERS.iter().map(|p| {
        let (free_icon, free_col) = if p.free { ("★ ", GREEN) } else { ("  ", FG2) };
        ListItem::new(Line::from(vec![
            Span::styled(free_icon, Style::default().fg(free_col)),
            Span::styled(format!("{:<13}", p.id), Style::default().fg(FROST2)),
            Span::styled(p.name, Style::default().fg(FG1)),
        ]))
    }).collect();

    f.render_widget(
        List::new(items)
            .block(styled_block(" Providers  (★ free tier) ", FROST3))
            .style(Style::default().bg(BG1)),
        cols[0],
    );

    // Right: progress + current question
    let mut lines: Vec<Line> = vec![Line::from("")];
    for (i, (field, _)) in SETUP_STEPS.iter().enumerate() {
        if i < app.setup.fields.len() {
            let val = if *field == "api_key" { "••••••••••••".to_string() }
                      else { app.setup.fields[i].clone() };
            lines.push(Line::from(vec![
                Span::styled("  ✓ ", Style::default().fg(GREEN)),
                Span::styled(format!("{:<10}", field), Style::default().fg(FG2)),
                Span::styled(val, Style::default().fg(FG0)),
            ]));
        }
    }
    lines.push(Line::from(""));
    lines.push(Line::from(Span::styled(
        format!("  ▶  {}", app.setup_prompt()),
        Style::default().fg(FG0).add_modifier(Modifier::BOLD),
    )));

    f.render_widget(
        Paragraph::new(Text::from(lines))
            .block(styled_block(" Setup ", FROST2))
            .wrap(Wrap { trim: false })
            .style(Style::default().bg(BG1)),
        cols[1],
    );

    // ── Input ─────────────────────────────────────────────────────────
    let masked = if SETUP_STEPS.get(app.setup.step).map(|(f,_)| *f) == Some("api_key") {
        "•".repeat(app.input.len())
    } else { app.input.clone() };

    f.render_widget(
        Paragraph::new(Line::from(vec![
            Span::styled(" ▶ ", Style::default().fg(FROST2).add_modifier(Modifier::BOLD)),
            Span::styled(masked, Style::default().fg(FG0)),
            Span::styled("█", Style::default().fg(FROST2)),
        ]))
        .block(styled_block("", FROST2))
        .style(Style::default().bg(BG1)),
        rows[2],
    );

    f.render_widget(
        Paragraph::new("  Enter — confirm   Esc — back   Ctrl+C — quit")
            .style(Style::default().fg(FG2).bg(BG0)),
        rows[3],
    );
}

// ─────────────────────────────────────────────────────────────────────────────
//  CHAT SCREEN
// ─────────────────────────────────────────────────────────────────────────────

fn render_chat(f: &mut Frame, app: &App) {
    let area = f.area();
    let rows = Layout::default().direction(Direction::Vertical)
        .constraints([
            Constraint::Length(2),  // topbar (2 lines)
            Constraint::Min(6),     // main area
            Constraint::Length(3),  // input
            Constraint::Length(1),  // shortcuts bar
            Constraint::Length(1),  // token bar
        ])
        .split(area);

    render_topbar(f, app, rows[0]);
    render_main(f, app, rows[1]);
    render_input(f, app, rows[2]);
    render_shortcuts(f, app, rows[3]);
    render_token_bar(f, app, rows[4]);

    if app.permission != PermissionState::None {
        render_permission_dialog(f, app, area);
    }
}

// ── Topbar (2 rows) ──────────────────────────────────────────────────────────

fn render_topbar(f: &mut Frame, app: &App, area: Rect) {
    let rows = Layout::default().direction(Direction::Vertical)
        .constraints([Constraint::Length(1), Constraint::Length(1)])
        .split(area);

    // Row 1: logo + mode + primary agent
    let primary = app.config.primary_api()
        .map(|a| format!("{} · {}", a.label, a.model))
        .unwrap_or_else(|| "no agent — /add".to_string());
    let n = app.config.apis.len();

    let (mode_color, mode_bg) = match app.config.mode {
        crate::config::Mode::Plan => (BG0,   FROST3),
        crate::config::Mode::Safe => (BG0,   YELLOW),
        crate::config::Mode::Max  => (BG0,   RED),
    };

    let mut row1: Vec<Span> = vec![
        Span::styled(" ◈ rorocode ", Style::default().fg(FROST2).add_modifier(Modifier::BOLD).bg(BG1)),
        Span::styled(format!(" {} ", app.config.mode), Style::default().fg(mode_color).bg(mode_bg).add_modifier(Modifier::BOLD)),
        Span::styled(" ", Style::default().bg(BG0)),
        Span::styled(format!("★ {}", primary), Style::default().fg(GREEN)),
        Span::styled(format!("  ({} agent{})", n, if n==1{""} else {"s"}), Style::default().fg(FG2)),
    ];

    // Thinking indicator
    if app.is_thinking {
        let sp = spinner(app.tick);
        row1.push(Span::styled(format!("  {} working...", sp), Style::default().fg(YELLOW).add_modifier(Modifier::BOLD)));
    }

    f.render_widget(
        Paragraph::new(Line::from(row1)).style(Style::default().bg(BG0)),
        rows[0],
    );

    // Row 2: real progress bar with phases
    if app.is_thinking || app.is_streaming {
        let bar_width = (rows[1].width.saturating_sub(30)) as usize;
        let (filled, phase_text) = if app.progress_total > 0 {
            let f = (app.progress_step as usize * bar_width) / app.progress_total as usize;
            (f.min(bar_width), app.progress_phase.clone())
        } else {
            // Indeterminate spinner
            let pos = (app.tick as usize / 3) % (bar_width * 2);
            let f = if pos < bar_width { pos } else { bar_width * 2 - pos };
            (f, "thinking...".to_string())
        };

        let bar = format!("{}{}",
            "━".repeat(filled),
            "─".repeat(bar_width.saturating_sub(filled))
        );
        let pct = if app.progress_total > 0 {
            format!(" {}/{} ", app.progress_step, app.progress_total)
        } else {
            format!(" {} ", spinner(app.tick)) 
        };

        f.render_widget(
            Paragraph::new(Line::from(vec![
                Span::styled(pct, Style::default().fg(YELLOW).add_modifier(Modifier::BOLD)),
                Span::styled(bar, Style::default().fg(FROST4)),
                Span::styled(format!(" {} ", phase_text), Style::default().fg(FG2)),
            ])).style(Style::default().bg(BG0)),
            rows[1],
        );
    } else {
        f.render_widget(
            Paragraph::new(Line::from(vec![
                Span::styled("  ", Style::default().bg(BG0)),
                Span::styled(format!("{}", app.workdir.display()), Style::default().fg(FG2)),
            ])).style(Style::default().bg(BG0)),
            rows[1],
        );
    }
}

// ── Main area ────────────────────────────────────────────────────────────────

fn render_main(f: &mut Frame, app: &App, area: Rect) {
    if app.show_panel {
        let cols = Layout::default().direction(Direction::Horizontal)
            .constraints([Constraint::Min(30), Constraint::Length(44)])
            .split(area);
        render_messages(f, app, cols[0]);
        match app.panel {
            Panel::Agents   => render_agents(f, app, cols[1]),
            Panel::Chatroom => render_chatroom(f, app, cols[1]),
        }
    } else {
        render_messages(f, app, area);
    }
}

// ── Conversation ─────────────────────────────────────────────────────────────

fn render_messages(f: &mut Frame, app: &App, area: Rect) {
    let mut lines: Vec<Line> = Vec::new();

    if app.chat_messages.is_empty() {
        lines.extend(welcome_screen(&app.workdir.display().to_string()));
    }

    for msg in &app.chat_messages {
        lines.push(Line::from(""));
        match msg.role.as_str() {
            "user" => {
                lines.push(Line::from(vec![
                    Span::styled(" ╭─ You ", Style::default().fg(YELLOW).add_modifier(Modifier::BOLD)),
                    Span::styled("─────────────────────────", Style::default().fg(BG2)),
                ]));
                for line in msg.content.lines() {
                    lines.push(Line::from(vec![
                        Span::styled(" │ ", Style::default().fg(YELLOW)),
                        Span::styled(line.to_string(), Style::default().fg(FG0)),
                    ]));
                }
                lines.push(Line::from(Span::styled(" ╰──", Style::default().fg(YELLOW))));
            }
            "assistant" => {
                lines.push(Line::from(vec![
                    Span::styled(" ╭─ Agents ", Style::default().fg(GREEN).add_modifier(Modifier::BOLD)),
                    Span::styled("──────────────────────", Style::default().fg(BG2)),
                ]));
                render_markdown_lines(&msg.content, &mut lines);
                lines.push(Line::from(Span::styled(" ╰──", Style::default().fg(GREEN))));
            }
            _ => {
                // System / error messages
                let is_error = msg.content.starts_with('✗') || msg.content.contains("Error");
                let (icon, col) = if is_error { ("✗", RED) } else { ("◆", PURPLE) };
                lines.push(Line::from(vec![
                    Span::styled(format!(" {} ", icon), Style::default().fg(col)),
                    Span::styled(&msg.content, Style::default().fg(if is_error { RED } else { FG2 })),
                ]));
            }
        }
    }

    // Thinking indicator (only show if NOT streaming — streaming shows live in messages)
    if app.is_thinking && !app.is_streaming && app.streaming_content.is_empty() {
        lines.push(Line::from(""));
        let sp = spinner(app.tick);
        lines.push(Line::from(vec![
            Span::styled(" ╭─ Agents ", Style::default().fg(GREEN)),
            Span::styled("──────────────────────", Style::default().fg(BG2)),
        ]));
        lines.push(Line::from(vec![
            Span::styled(" │ ", Style::default().fg(GREEN)),
            Span::styled(format!("{} ", sp), Style::default().fg(YELLOW).add_modifier(Modifier::BOLD)),
            Span::styled(if app.progress_phase.is_empty() { "thinking...".to_string() } else { app.progress_phase.clone() },
                Style::default().fg(FG2)),
        ]));
    }
    // Streaming cursor at end of last assistant message
    if app.is_streaming {
        lines.push(Line::from(vec![
            Span::styled(" ╰── ", Style::default().fg(GREEN)),
            Span::styled("█", Style::default().fg(FROST2).add_modifier(Modifier::RAPID_BLINK)),
        ]));
    }

    let total   = lines.len() as u16;
    let visible = area.height.saturating_sub(2);
    let max_sc  = total.saturating_sub(visible);
    let scroll  = app.scroll.min(max_sc);

    f.render_widget(
        Paragraph::new(Text::from(lines))
            .block(styled_block(" Conversation ", FROST4))
            .wrap(Wrap { trim: false })
            .scroll((scroll, 0))
            .style(Style::default().bg(BG0)),
        area,
    );
}

/// Render message content with basic markdown/code awareness
fn render_markdown_lines(content: &str, lines: &mut Vec<Line>) {
    let mut in_code = false;
    let mut lang    = crate::highlight::Lang::Generic;
    for line in content.lines() {
        if line.starts_with("```") {
            in_code = !in_code;
            let lang_str = line.trim_start_matches('`').trim();
            if in_code {
                lang = crate::highlight::detect_lang(lang_str);
                lines.push(Line::from(vec![
                    Span::styled(" │ ", Style::default().fg(GREEN)),
                    Span::styled(format!("┌─ {} ", if lang_str.is_empty() { "code" } else { lang_str }), Style::default().fg(FROST3)),
                ]));
            } else {
                lines.push(Line::from(vec![
                    Span::styled(" │ ", Style::default().fg(GREEN)),
                    Span::styled("└──────────", Style::default().fg(FROST3)),
                ]));
            }
            continue;
        }

        if in_code {
            let mut hl = crate::highlight::highlight_line(line, lang);
            let mut spans = vec![
                Span::styled(" │ ", Style::default().fg(GREEN)),
                Span::styled("│ ", Style::default().fg(FROST4)),
            ];
            spans.extend(hl.spans);
            lines.push(Line::from(spans));
        } else if line.starts_with("# ") {
            lines.push(Line::from(vec![
                Span::styled(" │ ", Style::default().fg(GREEN)),
                Span::styled(line[2..].to_string(), Style::default().fg(FROST2).add_modifier(Modifier::BOLD)),
            ]));
        } else if line.starts_with("## ") {
            lines.push(Line::from(vec![
                Span::styled(" │ ", Style::default().fg(GREEN)),
                Span::styled(line[3..].to_string(), Style::default().fg(FROST3).add_modifier(Modifier::BOLD)),
            ]));
        } else if line.starts_with("* ") || line.starts_with("- ") || line.starts_with("• ") {
            lines.push(Line::from(vec![
                Span::styled(" │ ", Style::default().fg(GREEN)),
                Span::styled("  ◦ ", Style::default().fg(FROST2)),
                Span::styled(line[2..].to_string(), Style::default().fg(FG1)),
            ]));
        } else if line.len() > 1 && line.chars().next().map(|c| c.is_ascii_digit()).unwrap_or(false) && line.contains(". ") {
            // Numbered list
            lines.push(Line::from(vec![
                Span::styled(" │ ", Style::default().fg(GREEN)),
                Span::styled(format!("  {}", line), Style::default().fg(FG1)),
            ]));
        } else if line.starts_with("**") && line.ends_with("**") {
            let inner = line.trim_matches('*');
            lines.push(Line::from(vec![
                Span::styled(" │ ", Style::default().fg(GREEN)),
                Span::styled(inner.to_string(), Style::default().fg(FG0).add_modifier(Modifier::BOLD)),
            ]));
        } else {
            // Inline bold: **text** → colored
            lines.push(Line::from(vec![
                Span::styled(" │ ", Style::default().fg(GREEN)),
                Span::styled(line.to_string(), Style::default().fg(FG1)),
            ]));
        }
    }
}

fn welcome_screen(workdir: &str) -> Vec<Line<'static>> {
    let wd = workdir.to_string();
    vec![
        Line::from(""),
        Line::from(vec![
            Span::styled("  ◈ ", Style::default().fg(FROST2).add_modifier(Modifier::BOLD)),
            Span::styled("rorocode", Style::default().fg(FROST2).add_modifier(Modifier::BOLD)),
            Span::styled(" — multi-agent AI terminal", Style::default().fg(FG2)),
        ]),
        Line::from(""),
        Line::from(vec![
            Span::styled("  📁 ", Style::default().fg(FG2)),
            Span::styled(wd, Style::default().fg(FG2)),
        ]),
        Line::from(""),
        Line::from(Span::styled("  ────────────────────────────────", Style::default().fg(BG2))),
        Line::from(""),
        Line::from(vec![Span::styled("  💬 ", Style::default().fg(FROST2)), Span::styled("Ask me anything — I'll coordinate the team.", Style::default().fg(FG1))]),
        Line::from(vec![Span::styled("  📝 ", Style::default().fg(YELLOW)), Span::styled("In Max mode I can read/write files and run commands.", Style::default().fg(FG1))]),
        Line::from(vec![Span::styled("  👥 ", Style::default().fg(GREEN)),  Span::styled("Multiple agents work in parallel on complex tasks.", Style::default().fg(FG1))]),
        Line::from(""),
        Line::from(Span::styled("  ────────────────────────────────", Style::default().fg(BG2))),
        Line::from(""),
        Line::from(vec![Span::styled("  /help  ", Style::default().fg(FROST2)), Span::styled("commands", Style::default().fg(FG2))]),
        Line::from(vec![Span::styled("  /add   ", Style::default().fg(FROST2)), Span::styled("add an agent", Style::default().fg(FG2))]),
        Line::from(vec![Span::styled("  /mode  ", Style::default().fg(FROST2)), Span::styled("plan | safe | max", Style::default().fg(FG2))]),
        Line::from(vec![Span::styled("  /list  ", Style::default().fg(FROST2)), Span::styled("show all agents", Style::default().fg(FG2))]),
    ]
}

// ── Agents panel ─────────────────────────────────────────────────────────────

fn render_agents(f: &mut Frame, app: &App, area: Rect) {
    let mut items: Vec<ListItem> = Vec::new();

    if app.config.apis.is_empty() {
        items.push(ListItem::new(Line::from(vec![
            Span::styled("  ", Style::default()),
            Span::styled("No agents — type /add", Style::default().fg(FG2)),
        ])));
    }

    for api in &app.config.apis {
        let is_primary = api.is_primary;
        let (star, name_col, border_col) = if is_primary {
            ("★", FROST2, FROST3)
        } else {
            ("◦", FG1, FG2)
        };

        items.push(ListItem::new(vec![
            Line::from(vec![
                Span::styled(format!(" {} ", star), Style::default().fg(border_col).add_modifier(Modifier::BOLD)),
                Span::styled(&api.label, Style::default().fg(name_col).add_modifier(Modifier::BOLD)),
                if is_primary { Span::styled(" ← primary", Style::default().fg(FG2)) } else { Span::raw("") },
            ]),
            Line::from(vec![
                Span::styled("   id     ", Style::default().fg(FG2)),
                Span::styled(&api.id, Style::default().fg(FROST3)),
            ]),
            Line::from(vec![
                Span::styled("   model  ", Style::default().fg(FG2)),
                Span::styled(&api.model, Style::default().fg(GREEN)),
            ]),
            Line::from(vec![
                Span::styled("   via    ", Style::default().fg(FG2)),
                Span::styled(&api.provider, Style::default().fg(FROST4)),
            ]),
            Line::from(Span::styled("   ───────────────────", Style::default().fg(BG2))),
        ]));
    }

    // Mode badge at bottom
    let (mode_label, mode_col) = match app.config.mode {
        crate::config::Mode::Plan => (" 📋 PLAN — read only ", FROST3),
        crate::config::Mode::Safe => (" 🔒 SAFE — ask first ", YELLOW),
        crate::config::Mode::Max  => (" ⚡ MAX  — full access", RED),
    };

    f.render_widget(
        List::new(items)
            .block(Block::default()
                .title(format!(" Agents  [Tab→Chatroom] "))
                .title_bottom(Line::from(Span::styled(mode_label, Style::default().fg(mode_col).add_modifier(Modifier::BOLD))))
                .borders(Borders::ALL)
                .border_style(Style::default().fg(FROST4)))
            .style(Style::default().bg(BG1)),
        area,
    );
}

// ── Chatroom panel ───────────────────────────────────────────────────────────

fn render_chatroom(f: &mut Frame, app: &App, area: Rect) {
    let mut lines: Vec<Line> = Vec::new();

    if app.chatroom_msgs.is_empty() {
        lines.push(Line::from(""));
        lines.push(Line::from(Span::styled("  Send a message to see the", Style::default().fg(FG2))));
        lines.push(Line::from(Span::styled("  agents communicate here.", Style::default().fg(FG2))));
    }

    for msg in &app.chatroom_msgs {
        let time  = msg.timestamp.format("%H:%M:%S").to_string();
        let icon  = msg.type_icon();

        let (color, bg) = match &msg.msg_type {
            AgentMsgType::Result             => (GREEN,   BG0),
            AgentMsgType::Error              => (RED,     BG0),
            AgentMsgType::TaskAssignment     => (YELLOW,  BG0),
            AgentMsgType::PermissionWaiting  => (ORANGE,  BG0),
            AgentMsgType::PermissionGranted  => (GREEN,   BG0),
            AgentMsgType::PermissionDenied   => (RED,     BG0),
            AgentMsgType::FileWrite   { .. } => (PURPLE,  BG0),
            AgentMsgType::CmdRun      { .. } => (ORANGE,  BG0),
            AgentMsgType::FileRead    { .. } => (FROST2,  BG0),
            _                                => (FG2,     BG0),
        };

        // Header line
        lines.push(Line::from(vec![
            Span::styled(format!(" {} ", icon), Style::default().fg(color).bg(bg)),
            Span::styled(&msg.agent_label,      Style::default().fg(color).add_modifier(Modifier::BOLD).bg(bg)),
            Span::styled(format!(" {}", time),  Style::default().fg(FG2).bg(bg)),
        ]));

        // Content (up to 3 lines, 58 chars each)
        for (i, line) in msg.content.lines().take(3).enumerate() {
            let display = if line.chars().count() > 56 {
                let truncated: String = line.chars().take(53).collect();
                format!("{}…", truncated)
            } else {
                line.to_string()
            };
            let text_col = if i == 0 { FG1 } else { FG2 };
            lines.push(Line::from(Span::styled(format!("   {}", display), Style::default().fg(text_col))));
        }
        lines.push(Line::from(Span::styled("   ─────────────────────", Style::default().fg(BG2))));
    }

    let total   = lines.len() as u16;
    let visible = area.height.saturating_sub(2);
    let max_sc  = total.saturating_sub(visible);
    let scroll  = app.chatroom_scroll.min(max_sc);

    f.render_widget(
        Paragraph::new(Text::from(lines))
            .block(Block::default()
                .title(" Agent Chatroom  [Tab→Agents] ")
                .borders(Borders::ALL)
                .border_style(Style::default().fg(PURPLE)))
            .wrap(Wrap { trim: false })
            .scroll((scroll, 0))
            .style(Style::default().bg(BG1)),
        area,
    );
}

// ── Input ─────────────────────────────────────────────────────────────────────

fn render_input(f: &mut Frame, app: &App, area: Rect) {
    let (title, border_col, prefix_col) = if app.permission != PermissionState::None {
        (" ⏳ Permission required — y = approve  n = deny ", ORANGE, ORANGE)
    } else if app.is_streaming {
        (" ◉ streaming response... ", FROST3, FROST3)
    } else if app.is_thinking {
        (" ⟳ working... ", FG2, FG2)
    } else if app.input.starts_with('/') {
        (" ⌘ command ", PURPLE, PURPLE)
    } else {
        (" message ", FROST4, FROST2)
    };

    let cursor = if !app.is_thinking { "█" } else { " " };

    f.render_widget(
        Paragraph::new(Line::from(vec![
            Span::styled(" ▶ ", Style::default().fg(prefix_col).add_modifier(Modifier::BOLD)),
            Span::styled(app.input.clone(), Style::default().fg(FG0)),
            Span::styled(cursor, Style::default().fg(FROST2)),
        ]))
        .block(styled_block(title, border_col))
        .style(Style::default().bg(BG1)),
        area,
    );
}

// ── Shortcuts bar ─────────────────────────────────────────────────────────────

fn render_shortcuts(f: &mut Frame, _app: &App, area: Rect) {
    let shortcuts = vec![
        ("Enter","send"), ("Tab","panel"), ("F2","toggle"),
        ("↑↓","scroll"), ("Ctrl+X","cancel"), ("Ctrl+C","quit"),
    ];
    let mut spans: Vec<Span> = vec![Span::styled(" ", Style::default().bg(BG0))];
    for (key, label) in &shortcuts {
        spans.push(Span::styled(format!(" {} ", key), Style::default().fg(BG0).bg(FROST4).add_modifier(Modifier::BOLD)));
        spans.push(Span::styled(format!(" {} ", label), Style::default().fg(FG2).bg(BG0)));
        spans.push(Span::styled(" ", Style::default().bg(BG0)));
    }
    f.render_widget(Paragraph::new(Line::from(spans)).style(Style::default().bg(BG0)), area);
}

fn render_token_bar(f: &mut Frame, app: &App, area: Rect) {
    let free_icon = if app.prefer_free { "★free" } else { "  all" };
    let cache_entries = tokio::runtime::Handle::try_current()
        .map(|_| 0usize).unwrap_or(0); // placeholder

    let spans = vec![
        Span::styled(format!(" {} ", free_icon), Style::default().fg(if app.prefer_free { GREEN } else { FG2 }).add_modifier(Modifier::BOLD)),
        Span::styled("│ ", Style::default().fg(BG2)),
        Span::styled(
            if app.token_display.is_empty() { " ready ".to_string() } else { format!(" {} ", app.token_display) },
            Style::default().fg(FG2)
        ),
    ];
    f.render_widget(Paragraph::new(Line::from(spans)).style(Style::default().bg(BG0)), area);
}

// ── Permission dialog ────────────────────────────────────────────────────────

fn render_permission_dialog(f: &mut Frame, app: &App, area: Rect) {
    let PermissionState::Waiting { agent_id, description } = &app.permission else { return };

    let w = area.width.min(72).max(40);
    let h = 10u16;
    let x = (area.width.saturating_sub(w)) / 2 + area.x;
    let y = (area.height.saturating_sub(h)) / 2 + area.y;
    let dialog = Rect::new(x, y, w, h);

    f.render_widget(Clear, dialog);

    let lines = vec![
        Line::from(""),
        Line::from(vec![
            Span::styled("  ⚡ Agent ", Style::default().fg(ORANGE).add_modifier(Modifier::BOLD)),
            Span::styled(agent_id.as_str(), Style::default().fg(FROST2).add_modifier(Modifier::BOLD)),
            Span::styled(" wants to:", Style::default().fg(FG1)),
        ]),
        Line::from(""),
        Line::from(vec![
            Span::styled("  ▸ ", Style::default().fg(ORANGE)),
            Span::styled(description.as_str(), Style::default().fg(FG0).add_modifier(Modifier::BOLD)),
        ]),
        Line::from(""),
        Line::from(Span::styled("  ─────────────────────────────────────────────────", Style::default().fg(BG2))),
        Line::from(""),
        Line::from(vec![
            Span::styled("   y ", Style::default().fg(BG0).bg(GREEN).add_modifier(Modifier::BOLD)),
            Span::styled(" Approve    ", Style::default().fg(FG2)),
            Span::styled("   n ", Style::default().fg(BG0).bg(RED).add_modifier(Modifier::BOLD)),
            Span::styled(" Deny  ", Style::default().fg(FG2)),
            Span::styled("  then Enter", Style::default().fg(FG2)),
        ]),
    ];

    f.render_widget(
        Paragraph::new(Text::from(lines))
            .block(Block::default()
                .title(" ⚡ Permission Request ")
                .borders(Borders::ALL)
                .border_style(Style::default().fg(ORANGE)))
            .style(Style::default().bg(Color::Rgb(35, 25, 15))),
        dialog,
    );
}

// ── Helper ────────────────────────────────────────────────────────────────────

fn styled_block(title: &str, border_color: Color) -> Block {
    Block::default()
        .title(title)
        .borders(Borders::ALL)
        .border_style(Style::default().fg(border_color))
}

// ─────────────────────────────────────────────────────────────────────────────
//  HISTORY SCREEN
// ─────────────────────────────────────────────────────────────────────────────

pub fn render_history(f: &mut Frame, app: &App) {
    let area = f.area();
    f.render_widget(Paragraph::new("").style(Style::default().bg(BG0)), area);

    let rows = Layout::default().direction(Direction::Vertical)
        .constraints([Constraint::Length(3), Constraint::Min(5), Constraint::Length(1)])
        .split(area);

    // Header
    f.render_widget(
        Paragraph::new(Line::from(vec![
            Span::styled(" ◈ History ", Style::default().fg(FROST2).add_modifier(Modifier::BOLD)),
            Span::styled("— saved conversations", Style::default().fg(FG2)),
        ]))
        .block(Block::default().borders(Borders::BOTTOM).border_style(Style::default().fg(BG2)))
        .style(Style::default().bg(BG0)),
        rows[0],
    );

    if app.history_list.is_empty() {
        f.render_widget(
            Paragraph::new(vec![
                Line::from(""),
                Line::from(Span::styled("  No saved conversations yet.", Style::default().fg(FG2))),
                Line::from(Span::styled("  Conversations are saved automatically when a task completes.", Style::default().fg(FG2))),
            ])
            .style(Style::default().bg(BG0)),
            rows[1],
        );
    } else {
        let items: Vec<ListItem> = app.history_list.iter().enumerate().map(|(i, conv)| {
            let selected = i == app.history_cursor;
            let (title_col, date_col, bg) = if selected {
                (FROST2, FG1, BG2)
            } else {
                (FG1, FG2, BG0)
            };
            let prefix = if selected { " ▶ " } else { "   " };
            ListItem::new(vec![
                Line::from(vec![
                    Span::styled(prefix, Style::default().fg(FROST2).bg(bg)),
                    Span::styled(&conv.title, Style::default().fg(title_col).bg(bg).add_modifier(if selected { Modifier::BOLD } else { Modifier::empty() })),
                ]),
                Line::from(vec![
                    Span::styled("     ", Style::default().bg(bg)),
                    Span::styled(conv.date_display(), Style::default().fg(date_col).bg(bg)),
                    Span::styled(format!("  {} messages", conv.messages.len()), Style::default().fg(FG2).bg(bg)),
                ]),
                Line::from(Span::styled("   ─────────────────────────────────", Style::default().fg(BG2))),
            ])
        }).collect();

        f.render_widget(
            List::new(items)
                .block(Block::default()
                    .title(" Conversations ")
                    .borders(Borders::ALL)
                    .border_style(Style::default().fg(FROST4)))
                .style(Style::default().bg(BG0)),
            rows[1],
        );
    }

    // Shortcuts bar
    let shortcuts = vec![
        ("↑↓ / j k", "navigate"),
        ("Enter", "load"),
        ("d", "delete"),
        ("Esc", "back"),
    ];
    let mut spans: Vec<Span> = vec![Span::styled(" ", Style::default().bg(BG0))];
    for (key, label) in &shortcuts {
        spans.push(Span::styled(format!(" {} ", key), Style::default().fg(BG0).bg(FROST4).add_modifier(Modifier::BOLD)));
        spans.push(Span::styled(format!(" {} ", label), Style::default().fg(FG2).bg(BG0)));
        spans.push(Span::styled("  ", Style::default().bg(BG0)));
    }
    f.render_widget(Paragraph::new(Line::from(spans)).style(Style::default().bg(BG0)), rows[2]);
}
