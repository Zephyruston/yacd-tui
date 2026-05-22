use std::{collections::BTreeMap, time::Duration};

use bytesize::ByteSize;
use chrono::Local;
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::DefaultTerminal;
use ratatui_themes::{Theme, ThemeName};
use serde_json::json;
use tokio::time;

use crate::{
    api::ApiClient,
    event::{AppEvent, Event, EventHandler},
    model::{
        ClashConfig, Connection, ConnectionsResponse, LogLine, Proxy, ProxyProvider, Rule,
        RuleProvider, Snapshot, Traffic,
    },
};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Page {
    Overview,
    Proxies,
    Connections,
    Rules,
    Logs,
    Config,
    Help,
}

impl Page {
    pub const ALL: [Page; 7] = [
        Page::Overview,
        Page::Proxies,
        Page::Connections,
        Page::Rules,
        Page::Logs,
        Page::Config,
        Page::Help,
    ];

    pub fn title(self) -> &'static str {
        match self {
            Page::Overview => "Overview",
            Page::Proxies => "Proxies",
            Page::Connections => "Connections",
            Page::Rules => "Rules",
            Page::Logs => "Logs",
            Page::Config => "Config",
            Page::Help => "Help",
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum InputMode {
    Normal,
    Filter,
    EditConfig,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ConfigField {
    Mode,
    LogLevel,
    AllowLan,
    Port,
    SocksPort,
    MixedPort,
    RedirPort,
}

impl ConfigField {
    pub const ALL: [ConfigField; 7] = [
        ConfigField::Mode,
        ConfigField::LogLevel,
        ConfigField::AllowLan,
        ConfigField::Port,
        ConfigField::SocksPort,
        ConfigField::MixedPort,
        ConfigField::RedirPort,
    ];

    pub fn label(self) -> &'static str {
        match self {
            ConfigField::Mode => "mode",
            ConfigField::LogLevel => "log-level",
            ConfigField::AllowLan => "allow-lan",
            ConfigField::Port => "port",
            ConfigField::SocksPort => "socks-port",
            ConfigField::MixedPort => "mixed-port",
            ConfigField::RedirPort => "redir-port",
        }
    }
}

#[derive(Debug)]
pub enum Action {
    None,
    Refresh,
    SwitchProxy { group: String, proxy: String },
    DelayProxy(String),
    DelayCurrentGroup,
    UpdateCurrentProvider,
    HealthcheckCurrentProvider,
    UpdateCurrentRuleProvider,
    CloseCurrentConnection,
    CloseAllConnections,
    PatchConfig(ConfigField, String),
}

#[derive(Debug)]
pub struct App {
    pub running: bool,
    pub api: ApiClient,
    pub events: EventHandler,
    pub page: Page,
    pub input_mode: InputMode,
    pub status: String,
    pub theme: Theme,
    pub filter: String,
    pub traffic: Traffic,
    pub traffic_up: Vec<u64>,
    pub traffic_down: Vec<u64>,
    pub config: ClashConfig,
    pub config_edit: String,
    pub proxies: BTreeMap<String, Proxy>,
    pub proxy_providers: BTreeMap<String, ProxyProvider>,
    pub proxy_groups: Vec<String>,
    pub proxy_names: Vec<String>,
    pub group_idx: usize,
    pub proxy_idx: usize,
    pub provider_idx: usize,
    pub connections: Vec<Connection>,
    pub closed_connections: Vec<Connection>,
    pub selected_conn: usize,
    pub upload_total: u64,
    pub download_total: u64,
    pub rules: Vec<Rule>,
    pub rule_providers: BTreeMap<String, RuleProvider>,
    pub rule_idx: usize,
    pub rule_provider_idx: usize,
    pub logs: Vec<LogLine>,
    pub log_idx: usize,
    pub paused_connections: bool,
    pub paused_logs: bool,
    pub latency_url: String,
    pub config_field_idx: usize,
}

impl App {
    pub fn new(api: ApiClient, latency_url: String) -> Self {
        Self {
            running: true,
            api,
            events: EventHandler::new(),
            page: Page::Overview,
            input_mode: InputMode::Normal,
            status: "starting".into(),
            theme: Theme::new(ThemeName::TokyoNight),
            filter: String::new(),
            traffic: Traffic::default(),
            traffic_up: vec![0; 120],
            traffic_down: vec![0; 120],
            config: ClashConfig::default(),
            config_edit: String::new(),
            proxies: BTreeMap::new(),
            proxy_providers: BTreeMap::new(),
            proxy_groups: Vec::new(),
            proxy_names: Vec::new(),
            group_idx: 0,
            proxy_idx: 0,
            provider_idx: 0,
            connections: Vec::new(),
            closed_connections: Vec::new(),
            selected_conn: 0,
            upload_total: 0,
            download_total: 0,
            rules: Vec::new(),
            rule_providers: BTreeMap::new(),
            rule_idx: 0,
            rule_provider_idx: 0,
            logs: Vec::new(),
            log_idx: 0,
            paused_connections: false,
            paused_logs: false,
            latency_url,
            config_field_idx: 0,
        }
    }

    pub async fn run(mut self, mut terminal: DefaultTerminal) -> color_eyre::Result<()> {
        self.spawn_workers();
        self.refresh();
        while self.running {
            terminal.draw(|frame| frame.render_widget(&self, frame.area()))?;
            match self.events.next().await? {
                Event::Tick => {}
                Event::Crossterm(event) => match event {
                    crossterm::event::Event::Key(key_event)
                        if key_event.kind == crossterm::event::KeyEventKind::Press =>
                    {
                        let action = self.handle_key_events(key_event);
                        self.run_action(action);
                    }
                    _ => {}
                },
                Event::App(app_event) => self.handle_app_event(app_event),
            }
        }
        Ok(())
    }

    fn spawn_workers(&self) {
        let sender = self.events.sender();
        let api = self.api.clone();
        tokio::spawn(async move {
            loop {
                if let Err(err) = api.stream_traffic(sender.clone()).await {
                    let _ = sender.send(Event::App(AppEvent::Error(format!("traffic: {err}"))));
                }
                time::sleep(Duration::from_secs(2)).await;
            }
        });

        let sender = self.events.sender();
        let api = self.api.clone();
        tokio::spawn(async move {
            loop {
                if let Err(err) = api.stream_connections(sender.clone()).await {
                    let _ = sender.send(Event::App(AppEvent::Error(format!("connections: {err}"))));
                }
                time::sleep(Duration::from_secs(2)).await;
            }
        });

        let sender = self.events.sender();
        let api = self.api.clone();
        tokio::spawn(async move {
            loop {
                let level = "debug".to_string();
                if let Err(err) = api.stream_logs(sender.clone(), level).await {
                    let _ = sender.send(Event::App(AppEvent::Error(format!("logs: {err}"))));
                }
                time::sleep(Duration::from_secs(2)).await;
            }
        });
    }

    pub fn handle_key_events(&mut self, key_event: KeyEvent) -> Action {
        match self.input_mode {
            InputMode::Filter => return self.handle_filter_key(key_event),
            InputMode::EditConfig => return self.handle_config_edit_key(key_event),
            InputMode::Normal => {}
        }

        match key_event.code {
            KeyCode::Esc | KeyCode::Char('q') => {
                Action::PatchConfig(ConfigField::Mode, "__quit__".into())
            }
            KeyCode::Char('c' | 'C') if key_event.modifiers == KeyModifiers::CONTROL => {
                Action::PatchConfig(ConfigField::Mode, "__quit__".into())
            }
            KeyCode::Tab => {
                self.next_page();
                Action::None
            }
            KeyCode::BackTab => {
                self.prev_page();
                Action::None
            }
            KeyCode::Char('?') => {
                self.page = Page::Help;
                Action::None
            }
            KeyCode::Char('t') => {
                self.theme.next();
                self.status = format!("theme: {}", self.theme.name.display_name());
                Action::None
            }
            KeyCode::Char('T') => {
                self.theme.prev();
                self.status = format!("theme: {}", self.theme.name.display_name());
                Action::None
            }
            KeyCode::Char('/') => {
                self.input_mode = InputMode::Filter;
                Action::None
            }
            KeyCode::Char('r') => Action::Refresh,
            KeyCode::Down | KeyCode::Char('j') => {
                self.move_selection(1);
                Action::None
            }
            KeyCode::Up | KeyCode::Char('k') => {
                self.move_selection(-1);
                Action::None
            }
            KeyCode::Right | KeyCode::Char('l') if self.page == Page::Proxies => {
                self.next_proxy_group();
                Action::None
            }
            KeyCode::Left | KeyCode::Char('h') if self.page == Page::Proxies => {
                self.prev_proxy_group();
                Action::None
            }
            KeyCode::Enter => self.primary_action(),
            KeyCode::Char('d') => self
                .current_proxy()
                .map_or(Action::None, Action::DelayProxy),
            KeyCode::Char('D') => Action::DelayCurrentGroup,
            KeyCode::Char('u') => match self.page {
                Page::Proxies => Action::UpdateCurrentProvider,
                Page::Rules => Action::UpdateCurrentRuleProvider,
                _ => Action::None,
            },
            KeyCode::Char('U') if self.page == Page::Proxies => Action::HealthcheckCurrentProvider,
            KeyCode::Char('p') => {
                match self.page {
                    Page::Connections => self.paused_connections = !self.paused_connections,
                    Page::Logs => self.paused_logs = !self.paused_logs,
                    _ => {}
                }
                Action::None
            }
            KeyCode::Char('x') if self.page == Page::Connections => Action::CloseCurrentConnection,
            KeyCode::Char('X') if self.page == Page::Connections => Action::CloseAllConnections,
            KeyCode::Char('e') if self.page == Page::Config => {
                self.input_mode = InputMode::EditConfig;
                self.config_edit = self.config_value(ConfigField::ALL[self.config_field_idx]);
                Action::None
            }
            _ => Action::None,
        }
    }

    fn handle_filter_key(&mut self, key_event: KeyEvent) -> Action {
        match key_event.code {
            KeyCode::Esc | KeyCode::Enter => self.input_mode = InputMode::Normal,
            KeyCode::Backspace => {
                self.filter.pop();
            }
            KeyCode::Char(c) => self.filter.push(c),
            _ => {}
        }
        Action::None
    }

    fn handle_config_edit_key(&mut self, key_event: KeyEvent) -> Action {
        match key_event.code {
            KeyCode::Esc => {
                self.input_mode = InputMode::Normal;
                Action::None
            }
            KeyCode::Enter => {
                self.input_mode = InputMode::Normal;
                Action::PatchConfig(
                    ConfigField::ALL[self.config_field_idx],
                    self.config_edit.clone(),
                )
            }
            KeyCode::Backspace => {
                self.config_edit.pop();
                Action::None
            }
            KeyCode::Char(c) => {
                self.config_edit.push(c);
                Action::None
            }
            _ => Action::None,
        }
    }

    fn primary_action(&self) -> Action {
        match self.page {
            Page::Proxies => {
                let Some(proxy) = self.current_proxy() else {
                    return Action::None;
                };
                let Some(group) = self.current_group() else {
                    return Action::None;
                };
                Action::SwitchProxy { group, proxy }
            }
            Page::Config => Action::PatchConfig(
                ConfigField::ALL[self.config_field_idx],
                self.config_value(ConfigField::ALL[self.config_field_idx]),
            ),
            _ => Action::None,
        }
    }

    pub fn run_action(&mut self, action: Action) {
        match action {
            Action::None => {}
            Action::PatchConfig(_, ref v) if v == "__quit__" => self.quit(),
            Action::Refresh => self.refresh(),
            Action::SwitchProxy { group, proxy } => {
                self.status = format!("switching {group} -> {proxy}");
                let api = self.api.clone();
                let sender = self.events.sender();
                tokio::spawn(async move {
                    let result = api.switch_proxy(&group, &proxy).await;
                    send_result(sender, result, "proxy switched");
                });
            }
            Action::DelayProxy(name) => {
                let api = self.api.clone();
                let url = self.latency_url.clone();
                let sender = self.events.sender();
                tokio::spawn(async move {
                    let result = api
                        .delay(&name, &url)
                        .await
                        .map(|d| format!("{name}: {d} ms"));
                    send_status_result(sender, result);
                });
            }
            Action::DelayCurrentGroup => {
                let names = self.filtered_proxy_names();
                for name in names {
                    self.run_action(Action::DelayProxy(name));
                }
            }
            Action::UpdateCurrentProvider => {
                if let Some(name) = self.current_proxy_provider() {
                    let api = self.api.clone();
                    let sender = self.events.sender();
                    tokio::spawn(async move {
                        send_result(
                            sender,
                            api.update_proxy_provider(&name).await,
                            "proxy provider updated",
                        );
                    });
                }
            }
            Action::HealthcheckCurrentProvider => {
                if let Some(name) = self.current_proxy_provider() {
                    let api = self.api.clone();
                    let sender = self.events.sender();
                    tokio::spawn(async move {
                        send_result(
                            sender,
                            api.healthcheck_proxy_provider(&name).await,
                            "proxy provider healthcheck requested",
                        );
                    });
                }
            }
            Action::UpdateCurrentRuleProvider => {
                if let Some(name) = self.current_rule_provider() {
                    let api = self.api.clone();
                    let sender = self.events.sender();
                    tokio::spawn(async move {
                        send_result(
                            sender,
                            api.update_rule_provider(&name).await,
                            "rule provider updated",
                        );
                    });
                }
            }
            Action::CloseCurrentConnection => {
                if let Some(conn) = self.filtered_connections().get(self.selected_conn).cloned() {
                    let api = self.api.clone();
                    let sender = self.events.sender();
                    tokio::spawn(async move {
                        send_result(
                            sender,
                            api.close_connection(&conn.id).await,
                            "connection closed",
                        );
                    });
                }
            }
            Action::CloseAllConnections => {
                let api = self.api.clone();
                let sender = self.events.sender();
                tokio::spawn(async move {
                    send_result(
                        sender,
                        api.close_all_connections().await,
                        "all connections closed",
                    );
                });
            }
            Action::PatchConfig(field, value) => self.patch_config(field, value),
        }
    }

    fn patch_config(&mut self, field: ConfigField, value: String) {
        let patch = match field {
            ConfigField::Mode | ConfigField::LogLevel => json!({ field.label(): value }),
            ConfigField::AllowLan => json!({ field.label(): parse_bool(&value) }),
            ConfigField::Port
            | ConfigField::SocksPort
            | ConfigField::MixedPort
            | ConfigField::RedirPort => {
                let Ok(port) = value.parse::<u16>() else {
                    self.status = "invalid port".into();
                    return;
                };
                json!({ field.label(): port })
            }
        };
        let api = self.api.clone();
        let sender = self.events.sender();
        tokio::spawn(async move {
            send_result(sender, api.patch_config(patch).await, "config updated");
        });
    }

    pub fn handle_app_event(&mut self, app_event: AppEvent) {
        match app_event {
            AppEvent::Snapshot(snapshot) => self.apply_snapshot(*snapshot),
            AppEvent::Traffic(traffic) => {
                self.traffic = traffic;
                self.traffic_up.push(self.traffic.up);
                self.traffic_down.push(self.traffic.down);
                if self.traffic_up.len() > 120 {
                    self.traffic_up.remove(0);
                }
                if self.traffic_down.len() > 120 {
                    self.traffic_down.remove(0);
                }
            }
            AppEvent::Connections(data) if !self.paused_connections => self.apply_connections(data),
            AppEvent::Connections(_) => {}
            AppEvent::Log(line) if !self.paused_logs => {
                self.logs.push(line);
                if self.logs.len() > 1000 {
                    self.logs.remove(0);
                }
                self.log_idx = self.logs.len().saturating_sub(1);
            }
            AppEvent::Log(_) => {}
            AppEvent::Status(status) => {
                self.status = status;
                self.refresh();
            }
            AppEvent::Error(error) => self.status = error,
            AppEvent::Refresh => self.refresh(),
            AppEvent::Quit => self.quit(),
        }
    }

    fn apply_snapshot(&mut self, snapshot: Snapshot) {
        self.config = snapshot.config;
        self.proxies = snapshot.proxies;
        self.proxy_providers = snapshot.proxy_providers;
        self.rules = snapshot.rules;
        self.rule_providers = snapshot.rule_providers;
        self.proxy_groups = group_names(&self.proxies);
        self.proxy_names = proxy_names(&self.proxies, &self.proxy_groups);
        clamp(&mut self.group_idx, self.proxy_groups.len());
        let current_group_len = self.current_group_members().len();
        clamp(&mut self.proxy_idx, current_group_len);
        clamp(&mut self.rule_idx, self.rules.len());
        self.status = format!("connected to {}", self.api.base_url());
    }

    fn apply_connections(&mut self, data: ConnectionsResponse) {
        let previous = std::mem::take(&mut self.connections);
        for old in previous.iter() {
            if !data.connections.iter().any(|new| new.id == old.id) {
                self.closed_connections.push(old.clone());
            }
        }
        if self.closed_connections.len() > 100 {
            let drop = self.closed_connections.len() - 100;
            self.closed_connections.drain(0..drop);
        }
        self.connections = data.connections;
        self.upload_total = data.upload_total;
        self.download_total = data.download_total;
        clamp(&mut self.selected_conn, self.connections.len());
    }

    fn refresh(&mut self) {
        let api = self.api.clone();
        let sender = self.events.sender();
        tokio::spawn(async move {
            match api.snapshot().await {
                Ok(snapshot) => {
                    let _ = sender.send(Event::App(AppEvent::Snapshot(Box::new(snapshot))));
                }
                Err(err) => {
                    let _ = sender.send(Event::App(AppEvent::Error(format!("refresh: {err}"))));
                }
            }
        });
    }

    fn next_page(&mut self) {
        let idx = Page::ALL.iter().position(|p| *p == self.page).unwrap_or(0);
        self.page = Page::ALL[(idx + 1) % Page::ALL.len()];
        self.filter.clear();
    }

    fn prev_page(&mut self) {
        let idx = Page::ALL.iter().position(|p| *p == self.page).unwrap_or(0);
        self.page = Page::ALL[(idx + Page::ALL.len() - 1) % Page::ALL.len()];
        self.filter.clear();
    }

    fn move_selection(&mut self, delta: isize) {
        match self.page {
            Page::Proxies => {
                let len = self.filtered_proxy_names().len();
                move_index(&mut self.proxy_idx, len, delta);
            }
            Page::Connections => {
                let len = self.filtered_connections().len();
                move_index(&mut self.selected_conn, len, delta);
            }
            Page::Rules => {
                let len = self.filtered_rules().len();
                move_index(&mut self.rule_idx, len, delta);
            }
            Page::Logs => {
                let len = self.filtered_logs().len();
                move_index(&mut self.log_idx, len, delta);
            }
            Page::Config => move_index(&mut self.config_field_idx, ConfigField::ALL.len(), delta),
            Page::Overview | Page::Help => {}
        }
    }

    pub fn current_group(&self) -> Option<String> {
        self.proxy_groups.get(self.group_idx).cloned()
    }

    pub fn current_group_proxy(&self) -> Option<&Proxy> {
        self.current_group()
            .as_deref()
            .and_then(|name| self.proxies.get(name))
    }

    pub fn current_group_members(&self) -> Vec<String> {
        self.current_group_proxy()
            .map(|proxy| proxy.all.clone())
            .unwrap_or_default()
    }

    pub fn current_proxy(&self) -> Option<String> {
        self.filtered_proxy_names().get(self.proxy_idx).cloned()
    }

    pub fn filtered_proxy_names(&self) -> Vec<String> {
        self.current_group_members()
            .iter()
            .filter(|name| {
                let proxy = self.proxies.get(*name);
                matches_filter(
                    &self.filter,
                    &[
                        name.as_str(),
                        proxy.map(|p| p.kind.as_str()).unwrap_or(""),
                        proxy.and_then(|p| p.provider.as_deref()).unwrap_or(""),
                    ],
                )
            })
            .cloned()
            .collect()
    }

    pub fn selected_proxy_target_group(&self) -> String {
        self.current_group().unwrap_or_else(|| "-".into())
    }

    fn next_proxy_group(&mut self) {
        if self.proxy_groups.is_empty() {
            return;
        }
        self.group_idx = (self.group_idx + 1) % self.proxy_groups.len();
        self.proxy_idx = current_group_now_idx(self).unwrap_or(0);
    }

    fn prev_proxy_group(&mut self) {
        if self.proxy_groups.is_empty() {
            return;
        }
        self.group_idx = (self.group_idx + self.proxy_groups.len() - 1) % self.proxy_groups.len();
        self.proxy_idx = current_group_now_idx(self).unwrap_or(0);
    }

    pub fn current_proxy_provider(&self) -> Option<String> {
        self.proxy_providers.keys().nth(self.provider_idx).cloned()
    }

    pub fn current_rule_provider(&self) -> Option<String> {
        self.rule_providers
            .keys()
            .nth(self.rule_provider_idx)
            .cloned()
    }

    pub fn filtered_connections(&self) -> Vec<Connection> {
        self.connections
            .iter()
            .filter(|c| {
                matches_filter(
                    &self.filter,
                    &[
                        &c.metadata.host,
                        &c.metadata.destination_ip,
                        &c.rule,
                        &c.metadata.process_path,
                    ],
                )
            })
            .cloned()
            .collect()
    }

    pub fn filtered_rules(&self) -> Vec<Rule> {
        self.rules
            .iter()
            .filter(|r| matches_filter(&self.filter, &[&r.kind, &r.payload, &r.proxy]))
            .cloned()
            .collect()
    }

    pub fn filtered_logs(&self) -> Vec<LogLine> {
        self.logs
            .iter()
            .filter(|l| matches_filter(&self.filter, &[&l.level, &l.payload]))
            .cloned()
            .collect()
    }

    pub fn config_value(&self, field: ConfigField) -> String {
        match field {
            ConfigField::Mode => self.config.mode.clone().unwrap_or_default(),
            ConfigField::LogLevel => self.config.log_level.clone().unwrap_or_default(),
            ConfigField::AllowLan => self.config.allow_lan.unwrap_or(false).to_string(),
            ConfigField::Port => opt_port(self.config.port),
            ConfigField::SocksPort => opt_port(self.config.socks_port),
            ConfigField::MixedPort => opt_port(self.config.mixed_port),
            ConfigField::RedirPort => opt_port(self.config.redir_port),
        }
    }

    pub fn traffic_label(&self) -> String {
        format!(
            "up {}/s down {}/s total up {} down {}",
            ByteSize(self.traffic.up),
            ByteSize(self.traffic.down),
            ByteSize(self.upload_total),
            ByteSize(self.download_total)
        )
    }

    pub fn quit(&mut self) {
        self.running = false;
    }
}

fn send_result(
    sender: tokio::sync::mpsc::UnboundedSender<Event>,
    result: anyhow::Result<()>,
    ok: &str,
) {
    match result {
        Ok(()) => {
            let _ = sender.send(Event::App(AppEvent::Status(ok.into())));
        }
        Err(err) => {
            let _ = sender.send(Event::App(AppEvent::Error(err.to_string())));
        }
    }
}

fn send_status_result(
    sender: tokio::sync::mpsc::UnboundedSender<Event>,
    result: anyhow::Result<String>,
) {
    match result {
        Ok(status) => {
            let _ = sender.send(Event::App(AppEvent::Status(status)));
        }
        Err(err) => {
            let _ = sender.send(Event::App(AppEvent::Error(err.to_string())));
        }
    }
}

fn group_names(proxies: &BTreeMap<String, Proxy>) -> Vec<String> {
    let mut names: Vec<String> = proxies
        .iter()
        .filter(|(_, p)| !p.all.is_empty())
        .map(|(name, _)| name.clone())
        .collect();
    if let Some(global) = proxies.get("GLOBAL") {
        let mut order = global.all.clone();
        order.push("GLOBAL".into());
        names.sort_by_key(|name| order.iter().position(|x| x == name).unwrap_or(usize::MAX));
    }
    names
}

fn proxy_names(proxies: &BTreeMap<String, Proxy>, group_names: &[String]) -> Vec<String> {
    let mut names = Vec::new();

    for group_name in group_names {
        collect_proxy_names(proxies, group_name, &mut names);
    }

    for (name, proxy) in proxies {
        if proxy.all.is_empty() && !names.contains(name) {
            names.push(name.clone());
        }
    }

    names
}

fn collect_proxy_names(proxies: &BTreeMap<String, Proxy>, name: &str, names: &mut Vec<String>) {
    let Some(proxy) = proxies.get(name) else {
        return;
    };

    if proxy.all.is_empty() {
        if !names.iter().any(|existing| existing == name) {
            names.push(name.to_string());
        }
        return;
    }

    for child in &proxy.all {
        collect_proxy_names(proxies, child, names);
    }
}

fn current_group_now_idx(app: &App) -> Option<usize> {
    let group = app.current_group_proxy()?;
    let now = group.now.as_ref()?;
    app.filtered_proxy_names()
        .iter()
        .position(|name| name == now)
}

fn move_index(idx: &mut usize, len: usize, delta: isize) {
    if len == 0 {
        *idx = 0;
    } else if delta > 0 {
        *idx = (*idx + 1).min(len - 1);
    } else {
        *idx = idx.saturating_sub(1);
    }
}

fn clamp(idx: &mut usize, len: usize) {
    if len == 0 {
        *idx = 0;
    } else if *idx >= len {
        *idx = len - 1;
    }
}

fn matches_filter(filter: &str, fields: &[&str]) -> bool {
    if filter.is_empty() {
        return true;
    }
    let filter = filter.to_lowercase();
    fields
        .iter()
        .any(|field| field.to_lowercase().contains(&filter))
}

fn opt_port(port: Option<u16>) -> String {
    port.map(|p| p.to_string()).unwrap_or_default()
}

fn parse_bool(value: &str) -> bool {
    matches!(
        value.to_ascii_lowercase().as_str(),
        "1" | "true" | "yes" | "on"
    )
}

pub fn log_now() -> String {
    Local::now().format("%y-%m-%d %H:%M:%S").to_string()
}
