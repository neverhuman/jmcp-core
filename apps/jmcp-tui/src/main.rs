use anyhow::Result;
use clap::Parser;
use ratatui::{
    backend::CrosstermBackend,
    layout::{Alignment, Rect},
    style::{Color, Modifier, Style},
    widgets::{Block, Borders, Paragraph},
    Frame, Terminal,
};
use serde_json::Value;
use std::{
    env,
    fs::OpenOptions,
    io,
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

const DEFAULT_API_URL: &str = "http://127.0.0.1:18877";

#[derive(Debug, Parser)]
struct Args {
    #[arg(long, env = "JMCP_API_URL", default_value = DEFAULT_API_URL)]
    server: String,
    #[arg(long)]
    once: bool,
    #[arg(long)]
    no_screen_floater: bool,
}

#[tokio::main]
async fn main() -> Result<()> {
    let args = Args::parse();
    let client = reqwest::Client::new();
    if args.once {
        let value = dashboard_value(&client, &args.server).await?;
        println!("{}", serde_json::to_string_pretty(&value)?);
        return Ok(());
    }

    let backend = CrosstermBackend::new(io::stdout());
    let mut terminal = Terminal::new(backend)?;
    let size = terminal.size()?;
    if !args.no_screen_floater {
        let _ = start_screen_floater(screen_floater_row(size.height));
    }
    let value = dashboard_value(&client, &args.server).await?;
    terminal.draw(|frame| {
        render_dashboard(frame, &value);
    })?;
    Ok(())
}

async fn dashboard_value(client: &reqwest::Client, server: &str) -> Result<Value> {
    Ok(serde_json::json!({
        "systems": get_json(client, server, "/systems").await?,
        "work_orders": get_json(client, server, "/work-orders").await?,
        "approvals": get_json(client, server, "/approvals").await?,
        "evidence": get_json(client, server, "/evidence").await?,
        "replay": get_json(client, server, "/replay").await?,
    }))
}

async fn get_json(client: &reqwest::Client, server: &str, path: &str) -> Result<Value> {
    Ok(client
        .get(format!("{server}{path}"))
        .send()
        .await?
        .json()
        .await?)
}

fn render_dashboard(frame: &mut Frame<'_>, value: &Value) {
    let area = frame.size();
    let text = serde_json::to_string_pretty(value).unwrap_or_else(|_| "[]".to_owned());
    frame.render_widget(
        Paragraph::new(text).block(
            Block::default()
                .title("JMCP Work Orders")
                .borders(Borders::ALL),
        ),
        area,
    );
    render_screen_badge(frame, area);
}

fn render_screen_badge(frame: &mut Frame<'_>, area: Rect) {
    let label = screen_badge_label();
    let rect = screen_badge_rect(area, &label);
    frame.render_widget(
        Paragraph::new(format!(" {label} "))
            .alignment(Alignment::Right)
            .style(screen_badge_style()),
        rect,
    );
}

fn screen_badge_label() -> String {
    match env::var("STY")
        .ok()
        .filter(|value| !value.trim().is_empty())
    {
        Some(sty) => {
            let session = clean_badge_text(screen_session_name(&sty));
            let window = env::var("WINDOW")
                .ok()
                .filter(|value| !value.trim().is_empty())
                .map(|value| format!(" #{value}"))
                .unwrap_or_else(String::new);
            format!("[ SCREEN: {session}{window} ]")
        }
        None => "[ NO SCREEN ]".to_owned(),
    }
}

fn screen_session_name(sty: &str) -> String {
    let name = sty
        .split_once('.')
        .map(|(_, name)| name)
        .filter(|name| !name.is_empty())
        .unwrap_or(sty);
    name.to_owned()
}

fn clean_badge_text(value: String) -> String {
    value
        .chars()
        .map(|ch| if ch.is_ascii_control() { ' ' } else { ch })
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

fn screen_badge_style() -> Style {
    if env::var("STY")
        .ok()
        .filter(|value| !value.is_empty())
        .is_some()
    {
        Style::default()
            .fg(Color::Cyan)
            .bg(Color::Blue)
            .add_modifier(Modifier::BOLD)
    } else {
        Style::default()
            .fg(Color::White)
            .bg(Color::Red)
            .add_modifier(Modifier::BOLD)
    }
}

fn screen_badge_rect(area: Rect, label: &str) -> Rect {
    let requested = label.chars().count() as u16 + 2;
    let width = requested.min(area.width.max(1));
    let right_padding = if area.width > width { 1 } else { 0 };
    let x = area.x + area.width.saturating_sub(width + right_padding);
    let y = area.y
        + area
            .height
            .saturating_sub(if area.height > 2 { 2 } else { 1 });
    Rect {
        x,
        y,
        width,
        height: 1,
    }
}

fn screen_floater_row(height: u16) -> u16 {
    if height > 2 {
        height - 1
    } else {
        height.max(1)
    }
}

fn start_screen_floater(row: u16) -> io::Result<()> {
    let Some(pty) = stdout_pty() else {
        return Ok(());
    };
    let row = row.to_string();
    let pty_stdout = OpenOptions::new().write(true).open(&pty)?;
    let status = screen_floater_command(&pty, &row)
        .stdout(Stdio::from(pty_stdout))
        .stderr(Stdio::null())
        .status()?;
    if !status.success() {
        eprintln!("screen floater failed with status {status}");
    }
    Ok(())
}

fn screen_floater_command(pty: &Path, row: &str) -> Command {
    let mut command = Command::new("bash");
    command
        .arg("--noprofile")
        .arg("--norc")
        .arg("-ic")
        .arg(
            r#"
source "$HOME/.bashrc" 2>/dev/null || true
if ! type screen-badge-float-start >/dev/null 2>&1 && [ -r "$HOME/.screen-badge.sh" ]; then
  source "$HOME/.screen-badge.sh" 2>/dev/null || true
fi
if type screen-badge-float-start >/dev/null 2>&1; then
  screen-badge-float-start --pty "$1" --row bottom --interval "${SCREEN_BADGE_INTERVAL:-0.1}" >/dev/null 2>&1
fi
"#,
        )
        .arg("jmcp-tui-screen-floater")
        .arg(pty)
        .arg(row)
        .env("SCREEN_BADGE_FLOAT", "0")
        .env("SCREEN_BADGE_ROW", row)
        .env("TERM", screen_floater_term());
    command
}

fn screen_floater_term() -> String {
    env::var("TERM")
        .ok()
        .filter(|value| !value.trim().is_empty() && value != "dumb")
        .unwrap_or_else(|| "xterm-256color".to_owned())
}

fn stdout_pty() -> Option<PathBuf> {
    let path = std::fs::read_link("/proc/self/fd/1").ok()?;
    let rendered = path.to_string_lossy();
    if rendered.starts_with("/dev/pts/") || rendered.starts_with("/dev/tty") {
        Some(path)
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn screen_badge_rect_places_badge_bottom_right_inside_border() {
        let rect = screen_badge_rect(Rect::new(0, 0, 120, 36), "[ NO SCREEN ]");

        assert_eq!(rect.y, 34);
        assert_eq!(rect.x + rect.width, 119);
    }

    #[test]
    fn screen_session_name_uses_gnu_screen_suffix() {
        assert_eq!(screen_session_name("12345.build-agent"), "build-agent");
        assert_eq!(screen_session_name("plain"), "plain");
    }

    #[test]
    fn screen_floater_row_matches_bottom_inner_tui_row() {
        assert_eq!(screen_floater_row(36), 35);
        assert_eq!(screen_floater_row(1), 1);
    }

    #[test]
    fn screen_floater_term_replaces_dumb_terminal() {
        let previous = env::var("TERM").ok();
        env::set_var("TERM", "dumb");

        assert_eq!(screen_floater_term(), "xterm-256color");

        match previous {
            Some(value) => env::set_var("TERM", value),
            None => env::remove_var("TERM"),
        }
    }
}
