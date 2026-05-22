use crate::api::ApiClient;
use crate::app::App;
use clap::Parser;

pub mod api;
pub mod app;
pub mod event;
pub mod model;
pub mod ui;

#[derive(Debug, Parser)]
#[command(
    name = "yacd-tui",
    version,
    about = "A Clash dashboard TUI inspired by yacd"
)]
struct Args {
    #[arg(long, env = "YACD_TUI_URL", default_value = "http://127.0.0.1:9090")]
    url: String,
    #[arg(long, env = "YACD_TUI_SECRET")]
    secret: Option<String>,
    #[arg(long, default_value = "http://www.gstatic.com/generate_204")]
    latency_url: String,
}

#[tokio::main]
async fn main() -> color_eyre::Result<()> {
    color_eyre::install()?;
    let args = Args::parse();
    let api = ApiClient::new(args.url, args.secret)
        .map_err(|err| color_eyre::eyre::eyre!(err.to_string()))?;
    let terminal = ratatui::init();
    let result = App::new(api, args.latency_url).run(terminal).await;
    ratatui::restore();
    result
}
