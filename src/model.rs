use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(rename_all = "kebab-case")]
pub struct ClashConfig {
    pub port: Option<u16>,
    #[serde(rename = "socks-port")]
    pub socks_port: Option<u16>,
    #[serde(rename = "mixed-port")]
    pub mixed_port: Option<u16>,
    #[serde(rename = "redir-port")]
    pub redir_port: Option<u16>,
    #[serde(rename = "tproxy-port")]
    pub tproxy_port: Option<u16>,
    pub mode: Option<String>,
    #[serde(rename = "log-level")]
    pub log_level: Option<String>,
    #[serde(rename = "allow-lan")]
    pub allow_lan: Option<bool>,
    pub ipv6: Option<bool>,
}

#[derive(Clone, Debug, Default, Deserialize)]
pub struct ProxiesResponse {
    pub proxies: BTreeMap<String, Proxy>,
}

#[derive(Clone, Debug, Default, Deserialize)]
pub struct Proxy {
    pub name: String,
    #[serde(rename = "type")]
    pub kind: String,
    #[serde(default)]
    pub history: Vec<LatencyHistory>,
    #[serde(default)]
    pub all: Vec<String>,
    pub now: Option<String>,
    #[serde(skip)]
    pub provider: Option<String>,
}

#[derive(Clone, Debug, Deserialize)]
pub struct LatencyHistory {
    pub time: String,
    pub delay: Option<u64>,
}

#[derive(Clone, Debug, Default, Deserialize)]
pub struct ProxyProvidersResponse {
    #[serde(default)]
    pub providers: BTreeMap<String, ProxyProvider>,
}

#[derive(Clone, Debug, Deserialize)]
pub struct ProxyProvider {
    pub name: String,
    #[serde(rename = "type")]
    pub kind: String,
    #[serde(rename = "updatedAt")]
    pub updated_at: Option<String>,
    #[serde(rename = "vehicleType")]
    pub vehicle_type: Option<String>,
    #[serde(default)]
    pub proxies: Vec<Proxy>,
}

#[derive(Clone, Debug, Default, Deserialize)]
pub struct RulesResponse {
    #[serde(default)]
    pub rules: Vec<Rule>,
}

#[derive(Clone, Debug, Deserialize)]
pub struct Rule {
    #[serde(default)]
    pub id: usize,
    #[serde(rename = "type")]
    pub kind: String,
    pub payload: String,
    pub proxy: String,
}

#[derive(Clone, Debug, Default, Deserialize)]
pub struct RuleProvidersResponse {
    #[serde(default)]
    pub providers: BTreeMap<String, RuleProvider>,
}

#[derive(Clone, Debug, Deserialize)]
pub struct RuleProvider {
    pub behavior: Option<String>,
    pub name: String,
    #[serde(rename = "ruleCount")]
    pub rule_count: Option<u64>,
    #[serde(rename = "type")]
    pub kind: String,
    #[serde(rename = "updatedAt")]
    pub updated_at: Option<String>,
    #[serde(rename = "vehicleType")]
    pub vehicle_type: Option<String>,
}

#[derive(Clone, Debug, Default, Deserialize)]
pub struct Traffic {
    #[serde(default)]
    pub up: u64,
    #[serde(default)]
    pub down: u64,
}

#[derive(Clone, Debug, Default, Deserialize)]
pub struct ConnectionsResponse {
    #[serde(rename = "downloadTotal", default)]
    pub download_total: u64,
    #[serde(rename = "uploadTotal", default)]
    pub upload_total: u64,
    #[serde(default)]
    pub connections: Vec<Connection>,
}

#[derive(Clone, Debug, Deserialize)]
pub struct Connection {
    pub id: String,
    pub metadata: ConnectionMetadata,
    #[serde(default)]
    pub upload: u64,
    #[serde(default)]
    pub download: u64,
    pub start: String,
    #[serde(default)]
    pub chains: Vec<String>,
    #[serde(default)]
    pub rule: String,
    #[serde(rename = "rulePayload")]
    pub rule_payload: Option<String>,
}

#[derive(Clone, Debug, Deserialize)]
pub struct ConnectionMetadata {
    #[serde(default)]
    pub network: String,
    #[serde(rename = "type", default)]
    pub kind: String,
    #[serde(rename = "sourceIP", default)]
    pub source_ip: String,
    #[serde(rename = "destinationIP", default)]
    pub destination_ip: String,
    #[serde(rename = "sourcePort", default)]
    pub source_port: String,
    #[serde(rename = "destinationPort", default)]
    pub destination_port: String,
    #[serde(default)]
    pub host: String,
    #[serde(rename = "processPath", default)]
    pub process_path: String,
}

#[derive(Clone, Debug, Deserialize)]
pub struct LogLine {
    #[serde(rename = "type", default)]
    pub level: String,
    #[serde(default)]
    pub payload: String,
    #[serde(skip)]
    pub time: String,
}

#[derive(Clone, Debug)]
pub struct Snapshot {
    pub config: ClashConfig,
    pub proxies: BTreeMap<String, Proxy>,
    pub proxy_providers: BTreeMap<String, ProxyProvider>,
    pub rules: Vec<Rule>,
    pub rule_providers: BTreeMap<String, RuleProvider>,
}
