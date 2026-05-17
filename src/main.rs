mod app;
mod cache;
mod router;
mod browser;
mod commands;
mod config;
mod executor;
mod highlight;
mod history;
mod imagegen;
mod orchestrator;
mod providers;
mod ui;

use app::{App, Screen};
use config::Config;

use anyhow::Result;
use crossterm::{
    event::{self, Event, KeyCode, KeyModifiers},
    execute,
    terminal::{disable_raw_mode, enable_raw_mode, EnterAlternateScreen, LeaveAlternateScreen},
};
use ratatui::{backend::CrosstermBackend, Terminal};
use std::{io, time::Duration};

#[tokio::main]
async fn main() -> Result<()> {
    let config = Config::load().unwrap_or_default();

    enable_raw_mode()?;
    let mut stdout = io::stdout();
    execute!(stdout, EnterAlternateScreen)?;
    let backend  = CrosstermBackend::new(stdout);
    let mut terminal = Terminal::new(backend)?;

    let res = run_app(&mut terminal, config).await;

    disable_raw_mode()?;
    execute!(terminal.backend_mut(), LeaveAlternateScreen)?;
    terminal.show_cursor()?;

    if let Err(e) = res { eprintln!("Error: {}", e); }
    Ok(())
}

async fn run_app(
    terminal: &mut Terminal<CrosstermBackend<io::Stdout>>,
    config:   Config,
) -> Result<()> {
    let mut app = App::new(config);

    loop {
        app.tick = app.tick.wrapping_add(1);
        app.poll_events();
        terminal.draw(|f| ui::render(f, &app))?;

        if !event::poll(Duration::from_millis(50))? { continue; }

        if let Event::Key(key) = event::read()? {
            // Ctrl+C — quit
            if key.modifiers.contains(KeyModifiers::CONTROL) && key.code == KeyCode::Char('c') {
                break;
            }
            // Ctrl+X — cancel task (works in any screen)
            if key.modifiers.contains(KeyModifiers::CONTROL) && key.code == KeyCode::Char('x') {
                app.cancel_task();
                continue;
            }

            match app.screen {
                Screen::Setup   => handle_setup_key(&mut app, key.code),
                Screen::Chat    => handle_chat_key(&mut app, key.code, key.modifiers),
                Screen::History => handle_history_key(&mut app, key.code),
            }
        }
    }

    Ok(())
}

fn handle_setup_key(app: &mut App, code: KeyCode) {
    match code {
        KeyCode::Esc => { if !app.config.apis.is_empty() { app.screen = Screen::Chat; } }
        KeyCode::Enter     => { let a = app.clear_input(); app.setup_advance(a); }
        KeyCode::Backspace => { app.backspace(); }
        KeyCode::Char(c)   => { app.insert_char(c); }
        _ => {}
    }
}

fn handle_chat_key(app: &mut App, code: KeyCode, mods: KeyModifiers) {
    match code {
        KeyCode::Enter => { if !app.is_thinking { app.submit(); } }

        KeyCode::Backspace => { app.backspace(); }
        KeyCode::Char(c)   => { app.insert_char(c); }

        KeyCode::Up   | KeyCode::PageUp   => app.scroll_up(),
        KeyCode::Down | KeyCode::PageDown => app.scroll_down(),

        KeyCode::Tab  => app.switch_panel(),
        KeyCode::F(1) => { app.input = "/help".to_string(); app.submit(); }
        KeyCode::F(2) => app.toggle_panel(),
        KeyCode::F(3) => app.cr_scroll_up(),
        KeyCode::F(4) => app.cr_scroll_down(),

        // F5 — open history
        KeyCode::F(5) => app.open_history(),

        KeyCode::Esc  => { app.input.clear(); }
        _ => {}
    }
}

fn handle_history_key(app: &mut App, code: KeyCode) {
    match code {
        KeyCode::Up   | KeyCode::Char('k') => app.history_up(),
        KeyCode::Down | KeyCode::Char('j') => app.history_down(),
        KeyCode::Enter                      => app.history_load_selected(),
        KeyCode::Char('d')                  => app.history_delete_selected(),
        KeyCode::Esc                        => { app.screen = Screen::Chat; }
        _ => {}
    }
}
