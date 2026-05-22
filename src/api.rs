use std::collections::BTreeMap;

use anyhow::{Context, anyhow};
use chrono::Local;
use futures_util::StreamExt;
use reqwest::header::{AUTHORIZATION, CONTENT_TYPE, HeaderMap, HeaderValue};
use serde::de::DeserializeOwned;
use serde_json::json;
use tokio::sync::mpsc;
use tokio_tungstenite::{connect_async, tungstenite::Message};

use crate::{
    event::{AppEvent, Event},
    model::{
        ClashConfig, ConnectionsResponse, LogLine, ProxiesResponse, ProxyProvidersResponse,
        RuleProvidersResponse, RulesResponse, Snapshot, Traffic,
    },
};

#[derive(Clone, Debug)]
pub struct ApiClient {
    base_url: String,
    secret: Option<String>,
    client: reqwest::Client,
}

impl ApiClient {
    pub fn new(base_url: String, secret: Option<String>) -> anyhow::Result<Self> {
        let base_url = base_url.trim_end_matches('/').to_string();
        let client = reqwest::Client::builder()
            .default_headers(headers(secret.as_deref())?)
            .build()
            .context("build HTTP client")?;
        Ok(Self {
            base_url,
            secret,
            client,
        })
    }

    pub fn base_url(&self) -> &str {
        &self.base_url
    }

    pub async fn snapshot(&self) -> anyhow::Result<Snapshot> {
        let (config, proxies, providers, rules, rule_providers) = tokio::join!(
            self.get::<ClashConfig>("/configs"),
            self.get::<ProxiesResponse>("/proxies"),
            self.get_proxy_providers(),
            self.get_rules(),
            self.get_rule_providers(),
        );
        let mut proxies = proxies?.proxies;
        let proxy_providers = providers?.providers;
        for provider in proxy_providers.values() {
            if provider.name == "default" || provider.vehicle_type.as_deref() == Some("Compatible")
            {
                continue;
            }
            for proxy in &provider.proxies {
                let mut p = proxy.clone();
                p.provider = Some(provider.name.clone());
                proxies.insert(p.name.clone(), p);
            }
        }
        Ok(Snapshot {
            config: config?,
            proxies,
            proxy_providers,
            rules: rules?,
            rule_providers: rule_providers?,
        })
    }

    async fn get_proxy_providers(&self) -> anyhow::Result<ProxyProvidersResponse> {
        match self
            .get::<ProxyProvidersResponse>("/providers/proxies")
            .await
        {
            Ok(v) => Ok(v),
            Err(_) => Ok(ProxyProvidersResponse::default()),
        }
    }

    async fn get_rule_providers(
        &self,
    ) -> anyhow::Result<BTreeMap<String, crate::model::RuleProvider>> {
        match self.get::<RuleProvidersResponse>("/providers/rules").await {
            Ok(v) => Ok(v.providers),
            Err(_) => Ok(BTreeMap::new()),
        }
    }

    async fn get_rules(&self) -> anyhow::Result<Vec<crate::model::Rule>> {
        let mut rules = self.get::<RulesResponse>("/rules").await?.rules;
        for (idx, rule) in rules.iter_mut().enumerate() {
            rule.id = idx;
        }
        Ok(rules)
    }

    pub async fn switch_proxy(&self, group: &str, name: &str) -> anyhow::Result<()> {
        let endpoint = format!("/proxies/{}", urlencoding::encode(group));
        self.client
            .put(self.url(&endpoint))
            .json(&json!({ "name": name }))
            .send()
            .await?
            .error_for_status()?;
        Ok(())
    }

    pub async fn switch_proxies(&self, groups: &[String], name: &str) -> anyhow::Result<()> {
        if groups.is_empty() {
            return Err(anyhow!("no selectable proxy group contains {name}"));
        }

        let mut last_error = None;
        let mut switched = 0;

        for group in groups {
            match self.switch_proxy(group, name).await {
                Ok(()) => switched += 1,
                Err(err) => last_error = Some(err),
            }
        }

        if switched > 0 {
            Ok(())
        } else {
            Err(last_error.unwrap_or_else(|| anyhow!("failed to switch proxy")))
        }
    }

    pub async fn delay(&self, name: &str, latency_url: &str) -> anyhow::Result<u64> {
        let endpoint = format!(
            "/proxies/{}/delay?timeout=5000&url={}",
            urlencoding::encode(name),
            urlencoding::encode(latency_url)
        );
        let value = self
            .client
            .get(self.url(&endpoint))
            .send()
            .await?
            .error_for_status()?
            .json::<serde_json::Value>()
            .await?;
        value["delay"]
            .as_u64()
            .ok_or_else(|| anyhow!("delay missing in response"))
    }

    pub async fn update_proxy_provider(&self, name: &str) -> anyhow::Result<()> {
        self.client
            .put(self.url(&format!("/providers/proxies/{}", urlencoding::encode(name))))
            .send()
            .await?
            .error_for_status()?;
        Ok(())
    }

    pub async fn healthcheck_proxy_provider(&self, name: &str) -> anyhow::Result<()> {
        self.client
            .get(self.url(&format!(
                "/providers/proxies/{}/healthcheck",
                urlencoding::encode(name)
            )))
            .send()
            .await?
            .error_for_status()?;
        Ok(())
    }

    pub async fn update_rule_provider(&self, name: &str) -> anyhow::Result<()> {
        self.client
            .put(self.url(&format!("/providers/rules/{}", urlencoding::encode(name))))
            .send()
            .await?
            .error_for_status()?;
        Ok(())
    }

    pub async fn close_connection(&self, id: &str) -> anyhow::Result<()> {
        self.client
            .delete(self.url(&format!("/connections/{}", urlencoding::encode(id))))
            .send()
            .await?
            .error_for_status()?;
        Ok(())
    }

    pub async fn close_all_connections(&self) -> anyhow::Result<()> {
        self.client
            .delete(self.url("/connections"))
            .send()
            .await?
            .error_for_status()?;
        Ok(())
    }

    pub async fn patch_config(&self, patch: serde_json::Value) -> anyhow::Result<()> {
        self.client
            .patch(self.url("/configs"))
            .json(&patch)
            .send()
            .await?
            .error_for_status()?;
        Ok(())
    }

    pub async fn stream_traffic(&self, sender: mpsc::UnboundedSender<Event>) -> anyhow::Result<()> {
        let (mut ws, _) = connect_async(self.ws_url("/traffic", &[("token", self.secret_value())]))
            .await
            .context("connect /traffic")?;
        while let Some(msg) = ws.next().await {
            if let Message::Text(text) = msg? {
                let traffic = serde_json::from_str::<Traffic>(&text)?;
                let _ = sender.send(Event::App(AppEvent::Traffic(traffic)));
            }
        }
        let _ = ws.close(None).await;
        Ok(())
    }

    pub async fn stream_connections(
        &self,
        sender: mpsc::UnboundedSender<Event>,
    ) -> anyhow::Result<()> {
        let (mut ws, _) =
            connect_async(self.ws_url("/connections", &[("token", self.secret_value())]))
                .await
                .context("connect /connections")?;
        while let Some(msg) = ws.next().await {
            if let Message::Text(text) = msg? {
                let connections = serde_json::from_str::<ConnectionsResponse>(&text)?;
                let _ = sender.send(Event::App(AppEvent::Connections(connections)));
            }
        }
        let _ = ws.close(None).await;
        Ok(())
    }

    pub async fn stream_logs(
        &self,
        sender: mpsc::UnboundedSender<Event>,
        level: String,
    ) -> anyhow::Result<()> {
        let (mut ws, _) = connect_async(self.ws_url(
            "/logs",
            &[("token", self.secret_value()), ("level", level.as_str())],
        ))
        .await
        .context("connect /logs")?;
        while let Some(msg) = ws.next().await {
            if let Message::Text(text) = msg?
                && let Ok(mut line) = serde_json::from_str::<LogLine>(&text)
            {
                line.time = Local::now().format("%y-%m-%d %H:%M:%S").to_string();
                let _ = sender.send(Event::App(AppEvent::Log(line)));
            }
        }
        let _ = ws.close(None).await;
        Ok(())
    }

    async fn get<T: DeserializeOwned>(&self, endpoint: &str) -> anyhow::Result<T> {
        Ok(self
            .client
            .get(self.url(endpoint))
            .send()
            .await?
            .error_for_status()?
            .json::<T>()
            .await?)
    }

    fn url(&self, endpoint: &str) -> String {
        format!("{}{}", self.base_url, endpoint)
    }

    fn ws_url(&self, endpoint: &str, params: &[(&str, &str)]) -> String {
        let mut base = self.base_url.clone();
        if base.starts_with("https://") {
            base.replace_range(0..5, "wss");
        } else if base.starts_with("http://") {
            base.replace_range(0..4, "ws");
        }
        let query = params
            .iter()
            .map(|(k, v)| format!("{k}={}", urlencoding::encode(v)))
            .collect::<Vec<_>>()
            .join("&");
        format!("{base}{endpoint}?{query}")
    }

    fn secret_value(&self) -> &str {
        self.secret.as_deref().unwrap_or("")
    }
}

fn headers(secret: Option<&str>) -> anyhow::Result<HeaderMap> {
    let mut headers = HeaderMap::new();
    headers.insert(CONTENT_TYPE, HeaderValue::from_static("application/json"));
    if let Some(secret) = secret.filter(|s| !s.is_empty()) {
        headers.insert(
            AUTHORIZATION,
            HeaderValue::from_str(&format!("Bearer {secret}")).context("invalid secret header")?,
        );
    }
    Ok(headers)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builds_ws_urls() {
        let api = ApiClient::new("http://127.0.0.1:9090/".into(), Some("s".into())).unwrap();
        assert_eq!(
            api.ws_url("/traffic", &[("token", api.secret_value())]),
            "ws://127.0.0.1:9090/traffic?token=s"
        );
    }
}
