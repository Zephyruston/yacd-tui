use bytesize::ByteSize;
use ratatui::{
    buffer::Buffer,
    layout::{Constraint, Direction, Layout, Rect},
    style::{Modifier, Style},
    text::{Line, Span},
    widgets::{
        Block, Borders, Cell, List, ListItem, Paragraph, Row, Sparkline, Table, Tabs, Widget,
    },
};
use ratatui_themes::ThemePalette;

use crate::{
    app::{App, ConfigField, InputMode, Page},
    model::{Connection, Proxy, Rule},
};

impl Widget for &App {
    fn render(self, area: Rect, buf: &mut Buffer) {
        let root = Layout::default()
            .direction(Direction::Vertical)
            .constraints([
                Constraint::Length(3),
                Constraint::Min(5),
                Constraint::Length(2),
            ])
            .split(area);

        render_tabs(self, root[0], buf);
        match self.page {
            Page::Overview => render_overview(self, root[1], buf),
            Page::Proxies => render_proxies(self, root[1], buf),
            Page::Connections => render_connections(self, root[1], buf),
            Page::Rules => render_rules(self, root[1], buf),
            Page::Logs => render_logs(self, root[1], buf),
            Page::Config => render_config(self, root[1], buf),
            Page::Help => render_help(root[1], buf),
        }
        render_status(self, root[2], buf);
    }
}

fn render_tabs(app: &App, area: Rect, buf: &mut Buffer) {
    let palette = app.theme.palette();
    let titles = Page::ALL
        .iter()
        .map(|p| Line::from(p.title()))
        .collect::<Vec<_>>();
    let selected = Page::ALL.iter().position(|p| *p == app.page).unwrap_or(0);
    Tabs::new(titles)
        .select(selected)
        .block(themed_block("yacd-tui", palette))
        .highlight_style(
            Style::default()
                .fg(palette.accent)
                .add_modifier(Modifier::BOLD),
        )
        .render(area, buf);
}

fn render_status(app: &App, area: Rect, buf: &mut Buffer) {
    let palette = app.theme.palette();
    let mode = match app.input_mode {
        InputMode::Normal => "NORMAL",
        InputMode::Filter => "FILTER",
        InputMode::EditConfig => "EDIT",
    };
    let filter = if app.filter.is_empty() {
        String::new()
    } else {
        format!(" filter: {}", app.filter)
    };
    Paragraph::new(format!(
        "{mode} | {} | theme {} | {}{}",
        app.page.title(),
        app.theme.name.display_name(),
        app.status,
        filter
    ))
    .style(Style::default().fg(palette.fg).bg(palette.bg))
    .block(
        Block::new()
            .borders(Borders::TOP)
            .border_style(Style::default().fg(palette.muted)),
    )
    .render(area, buf);
}

fn render_overview(app: &App, area: Rect, buf: &mut Buffer) {
    let palette = app.theme.palette();
    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(5),
            Constraint::Length(7),
            Constraint::Length(7),
            Constraint::Min(3),
        ])
        .split(area);
    Paragraph::new(vec![
        Line::from(app.traffic_label()).style(Style::default().fg(palette.accent)),
        Line::from(format!(
            "mode {} | log {} | allow-lan {} | backend {}",
            app.config.mode.as_deref().unwrap_or("-"),
            app.config.log_level.as_deref().unwrap_or("-"),
            app.config
                .allow_lan
                .map(|v| v.to_string())
                .unwrap_or_else(|| "-".into()),
            app.api.base_url()
        )),
    ])
    .style(Style::default().fg(palette.fg).bg(palette.bg))
    .block(themed_block("Summary", palette))
    .render(chunks[0], buf);
    Sparkline::default()
        .block(themed_block("Upload", palette))
        .data(&app.traffic_up)
        .style(Style::default().fg(palette.warning))
        .render(chunks[1], buf);
    Sparkline::default()
        .block(themed_block("Download", palette))
        .data(&app.traffic_down)
        .style(Style::default().fg(palette.success))
        .render(chunks[2], buf);
    Paragraph::new("Tab/Shift-Tab pages | / filter | r refresh | t/T theme | ? help | q quit")
        .style(Style::default().fg(palette.fg).bg(palette.bg))
        .block(themed_block("Keys", palette))
        .render(chunks[3], buf);
}

fn render_proxies(app: &App, area: Rect, buf: &mut Buffer) {
    let palette = app.theme.palette();
    let names = app.filtered_proxy_names();
    let visible_rows = area.height.saturating_sub(3) as usize;
    let start = scroll_start(app.proxy_idx, visible_rows, names.len());
    let rows = names
        .iter()
        .enumerate()
        .skip(start)
        .take(visible_rows)
        .map(|(idx, name)| {
            let proxy = app.proxies.get(name);
            let selected = idx == app.proxy_idx;
            let target = app.selected_proxy_target_group();
            proxy_row(name, proxy, &target, selected, palette)
        })
        .collect::<Vec<_>>();

    Table::new(
        rows,
        [
            Constraint::Percentage(34),
            Constraint::Length(14),
            Constraint::Length(10),
            Constraint::Percentage(28),
            Constraint::Percentage(18),
        ],
    )
    .header(
        Row::new(["name", "type", "delay", "provider", "switch group"])
            .style(Style::new().fg(palette.accent).bold()),
    )
    .block(themed_block(
        &format!(
            "Proxy Group {}: Enter switch | h/l change group | d delay | D delay visible | / filter",
            proxy_group_label(app)
        ),
        palette,
    ))
    .render(area, buf);
}

fn proxy_row(
    name: &str,
    proxy: Option<&Proxy>,
    target: &str,
    selected: bool,
    palette: ThemePalette,
) -> Row<'static> {
    let delay = proxy
        .and_then(|p| p.history.last())
        .and_then(|h| h.delay)
        .map(|d| format!("{d} ms"))
        .unwrap_or_else(|| "-".into());
    let style = if selected {
        selected_style(palette)
    } else {
        Style::default().fg(palette.fg).bg(palette.bg)
    };
    Row::new(vec![
        Cell::from(name.to_string()),
        Cell::from(proxy.map(|p| p.kind.clone()).unwrap_or_default()),
        Cell::from(delay),
        Cell::from(proxy.and_then(|p| p.provider.clone()).unwrap_or_default()),
        Cell::from(target.to_string()),
    ])
    .style(style)
}

fn render_connections(app: &App, area: Rect, buf: &mut Buffer) {
    let palette = app.theme.palette();
    let rows = app
        .filtered_connections()
        .iter()
        .enumerate()
        .map(|(idx, c)| conn_row(c, idx == app.selected_conn, palette))
        .collect::<Vec<_>>();
    Table::new(
        rows,
        [
            Constraint::Percentage(24),
            Constraint::Percentage(20),
            Constraint::Length(14),
            Constraint::Length(14),
            Constraint::Percentage(24),
            Constraint::Percentage(18),
        ],
    )
    .header(
        Row::new(["host", "source", "up", "down", "chains", "rule"])
            .style(Style::new().fg(palette.accent).bold()),
    )
    .block(themed_block(
        &format!(
            "Connections: {} active, {} closed | p pause={} | x close | X close all",
            app.connections.len(),
            app.closed_connections.len(),
            app.paused_connections
        ),
        palette,
    ))
    .render(area, buf);
}

fn conn_row(c: &Connection, selected: bool, palette: ThemePalette) -> Row<'static> {
    let host = if c.metadata.host.is_empty() {
        c.metadata.destination_ip.clone()
    } else {
        c.metadata.host.clone()
    };
    Row::new(vec![
        Cell::from(format!("{host}:{}", c.metadata.destination_port)),
        Cell::from(format!(
            "{}:{}",
            c.metadata.source_ip, c.metadata.source_port
        )),
        Cell::from(ByteSize(c.upload).to_string()),
        Cell::from(ByteSize(c.download).to_string()),
        Cell::from(c.chains.join(" / ")),
        Cell::from(rule_label(c)),
    ])
    .style(if selected {
        selected_style(palette)
    } else {
        Style::default().fg(palette.fg).bg(palette.bg)
    })
}

fn render_rules(app: &App, area: Rect, buf: &mut Buffer) {
    let palette = app.theme.palette();
    let chunks = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([Constraint::Percentage(70), Constraint::Percentage(30)])
        .split(area);
    let rows = app
        .filtered_rules()
        .iter()
        .enumerate()
        .map(|(idx, r)| rule_row(r, idx == app.rule_idx, palette))
        .collect::<Vec<_>>();
    Table::new(
        rows,
        [
            Constraint::Length(8),
            Constraint::Percentage(25),
            Constraint::Percentage(45),
            Constraint::Percentage(30),
        ],
    )
    .header(
        Row::new(["id", "type", "payload", "proxy"]).style(Style::new().fg(palette.accent).bold()),
    )
    .block(themed_block("Rules", palette))
    .render(chunks[0], buf);

    let items = app
        .rule_providers
        .values()
        .enumerate()
        .map(|(idx, p)| {
            let style = if idx == app.rule_provider_idx {
                selected_style(palette)
            } else {
                Style::default().fg(palette.fg).bg(palette.bg)
            };
            ListItem::new(format!(
                "{} ({})",
                p.name,
                p.rule_count
                    .map(|n| n.to_string())
                    .unwrap_or_else(|| "-".into())
            ))
            .style(style)
        })
        .collect::<Vec<_>>();
    List::new(items)
        .block(themed_block("Rule Providers: u update", palette))
        .render(chunks[1], buf);
}

fn rule_row(r: &Rule, selected: bool, palette: ThemePalette) -> Row<'static> {
    Row::new(vec![
        Cell::from(r.id.to_string()),
        Cell::from(r.kind.clone()),
        Cell::from(r.payload.clone()),
        Cell::from(r.proxy.clone()),
    ])
    .style(if selected {
        selected_style(palette)
    } else {
        Style::default().fg(palette.fg).bg(palette.bg)
    })
}

fn render_logs(app: &App, area: Rect, buf: &mut Buffer) {
    let palette = app.theme.palette();
    let items = app
        .filtered_logs()
        .iter()
        .enumerate()
        .rev()
        .take(area.height.saturating_sub(2) as usize)
        .map(|(idx, line)| {
            let color = match line.level.as_str() {
                "error" => palette.error,
                "warning" | "warn" => palette.warning,
                "debug" => palette.success,
                _ => palette.info,
            };
            let style = if idx == app.log_idx {
                selected_style(palette)
            } else {
                Style::default().fg(palette.fg).bg(palette.bg)
            };
            ListItem::new(Line::from(vec![
                Span::styled(
                    format!("{} ", line.time),
                    Style::default().fg(palette.muted),
                ),
                Span::styled(format!("{:<7}", line.level), Style::default().fg(color)),
                Span::raw(line.payload.clone()),
            ]))
            .style(style)
        })
        .collect::<Vec<_>>();
    List::new(items)
        .block(themed_block(
            &format!("Logs: p pause={} | / filter", app.paused_logs),
            palette,
        ))
        .render(area, buf);
}

fn render_config(app: &App, area: Rect, buf: &mut Buffer) {
    let palette = app.theme.palette();
    let rows = ConfigField::ALL
        .iter()
        .enumerate()
        .map(|(idx, field)| {
            let value = if app.input_mode == InputMode::EditConfig && idx == app.config_field_idx {
                app.config_edit.clone()
            } else {
                app.config_value(*field)
            };
            Row::new(vec![Cell::from(field.label()), Cell::from(value)]).style(
                if idx == app.config_field_idx {
                    selected_style(palette)
                } else {
                    Style::default().fg(palette.fg).bg(palette.bg)
                },
            )
        })
        .collect::<Vec<_>>();
    Table::new(rows, [Constraint::Length(18), Constraint::Percentage(70)])
        .header(Row::new(["field", "value"]).style(Style::new().fg(palette.accent).bold()))
        .block(themed_block(
            "Config: j/k select | e edit | Enter apply",
            palette,
        ))
        .render(area, buf);
}

fn render_help(area: Rect, buf: &mut Buffer) {
    Paragraph::new(vec![
        Line::from("Tab / Shift-Tab: switch page"),
        Line::from("j/k or Up/Down: move selection"),
        Line::from("/ filter, Esc/Enter leave filter"),
        Line::from("r refresh, t/T cycle theme, Enter primary action"),
        Line::from("Proxies: h/l choose proxy group, Enter switch selected node in that group"),
        Line::from("Connections: p pause, x close selected, X close all"),
        Line::from("Rules: u update selected rule provider"),
        Line::from("Config: e edit selected field"),
        Line::from("q / Esc / Ctrl-C quit"),
    ])
    .block(Block::bordered().title("Help"))
    .render(area, buf);
}

fn rule_label(c: &Connection) -> String {
    c.rule_payload
        .as_ref()
        .map(|payload| format!("{}({payload})", c.rule))
        .unwrap_or_else(|| c.rule.clone())
}

fn themed_block(title: &str, palette: ThemePalette) -> Block<'_> {
    Block::bordered()
        .title(title.to_string())
        .border_style(Style::default().fg(palette.muted))
        .title_style(Style::default().fg(palette.accent).bold())
        .style(Style::default().fg(palette.fg).bg(palette.bg))
}

fn selected_style(palette: ThemePalette) -> Style {
    Style::default().fg(palette.fg).bg(palette.selection)
}

fn proxy_group_label(app: &App) -> String {
    let name = app.selected_proxy_target_group();
    let now = app
        .current_group_proxy()
        .and_then(|proxy| proxy.now.as_deref())
        .unwrap_or("-");
    format!("{name} -> {now}")
}

fn scroll_start(selected: usize, visible_rows: usize, len: usize) -> usize {
    if visible_rows == 0 || len <= visible_rows {
        return 0;
    }

    let half_window = visible_rows / 2;
    selected
        .saturating_sub(half_window)
        .min(len.saturating_sub(visible_rows))
}
