//! Offline entry point for the cockpit's static review view.

use crate::review::{read_review_input, write_text_report};
use anyhow::{ensure, Context, Result};
use crossterm::cursor::{Hide, Show};
use crossterm::event::{self, Event, KeyCode, KeyEventKind, KeyModifiers};
use crossterm::execute;
use crossterm::terminal::{
    disable_raw_mode, enable_raw_mode, EnterAlternateScreen, LeaveAlternateScreen,
};
use nereus_agents::review::{review_submission, ReviewRequest};
use nereus_tui::{CockpitApp, FocusedPane};
use ratatui::backend::CrosstermBackend;
use ratatui::Terminal;
use std::fs::OpenOptions;
use std::io::{self, IsTerminal};
use std::path::Path;

pub async fn cockpit_command(path: &Path) -> Result<()> {
    ensure!(
        io::stdin().is_terminal() && io::stdout().is_terminal(),
        "the offline cockpit requires a terminal on stdin and stdout"
    );
    let source = read_source(path)?;
    let preview = source_preview(&source);
    let report = review_submission(ReviewRequest {
        source,
        compiler_stderr: None,
    })
    .await?;
    let mut text = Vec::new();
    write_text_report(&mut text, &report)?;
    let text = String::from_utf8(text).context("review report is not UTF-8")?;

    let mut app = CockpitApp::with_code(&preview);
    app.set_focus(FocusedPane::Guidance);
    let session = TerminalSession::enter().context("could not open the terminal cockpit")?;
    let outcome = run_view(&mut app, &text).context("could not run the terminal cockpit");
    let cleanup = session.finish().context("could not restore the terminal");
    outcome.and(cleanup)
}

fn read_source(path: &Path) -> Result<String> {
    ensure!(
        path.metadata()
            .context("could not access the source file")?
            .is_file(),
        "cockpit source must be a regular file"
    );
    let mut options = OpenOptions::new();
    options.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        // If the path was replaced with a FIFO after the metadata check, open cannot block.
        options.custom_flags(libc::O_NONBLOCK);
    }
    let file = options
        .open(path)
        .context("could not open the source file")?;
    ensure!(
        file.metadata()
            .context("could not inspect the source file")?
            .is_file(),
        "cockpit source must be a regular file"
    );
    let input = read_review_input(file, "could not read the source file")?;
    String::from_utf8(input).context("expected UTF-8 Rust source")
}

fn source_preview(source: &str) -> String {
    let mut preview = String::with_capacity(source.len());
    for ch in source.replace("\r\n", "\n").chars() {
        match ch {
            '\n' => preview.push(ch),
            '\t' => preview.push_str("    "),
            '\u{061c}'
            | '\u{200e}'
            | '\u{200f}'
            | '\u{202a}'..='\u{202e}'
            | '\u{2066}'..='\u{2069}' => {
                preview.push('\u{fffd}');
            }
            ch if ch.is_control() => preview.push('\u{fffd}'),
            ch => preview.push(ch),
        }
    }
    preview
}

fn run_view(app: &mut CockpitApp, report: &str) -> io::Result<()> {
    let mut terminal = Terminal::new(CrosstermBackend::new(io::stdout()))?;
    loop {
        terminal.draw(|frame| app.draw_static_review(frame, report))?;
        let Event::Key(key) = event::read()? else {
            continue;
        };
        if key.kind == KeyEventKind::Release {
            continue;
        }
        match key.code {
            KeyCode::Esc | KeyCode::Char('q') => return Ok(()),
            KeyCode::Char('c') if key.modifiers.contains(KeyModifiers::CONTROL) => return Ok(()),
            KeyCode::Tab | KeyCode::BackTab => {
                let pane = if app.focused_pane == FocusedPane::Guidance {
                    FocusedPane::Editor
                } else {
                    FocusedPane::Guidance
                };
                app.set_focus(pane);
            }
            KeyCode::Up => app.scroll_static_review(-1),
            KeyCode::Down => app.scroll_static_review(1),
            KeyCode::PageUp => app.scroll_static_review(-8),
            KeyCode::PageDown => app.scroll_static_review(8),
            _ => {}
        }
    }
}

struct TerminalSession {
    active: bool,
}

impl TerminalSession {
    fn enter() -> io::Result<Self> {
        enable_raw_mode()?;
        let session = Self { active: true };
        execute!(io::stdout(), EnterAlternateScreen, Hide)?;
        Ok(session)
    }

    fn finish(mut self) -> io::Result<()> {
        self.active = false;
        Self::restore()
    }

    fn restore() -> io::Result<()> {
        let raw = disable_raw_mode();
        let screen = execute!(io::stdout(), LeaveAlternateScreen);
        let cursor = execute!(io::stdout(), Show);
        raw.and(screen).and(cursor)
    }
}

impl Drop for TerminalSession {
    fn drop(&mut self) {
        if self.active {
            let _ = Self::restore();
        }
    }
}
