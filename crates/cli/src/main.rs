pub mod subcommands;

use alloy_primitives::{Address, B256, Bytes};
use clap::Parser;
use dotenvy::dotenv;
use evm::chain::ChainConfig;
use rpc::get_provider;
use std::env;
use subcommands::{Commands, handle_subcommands};

#[derive(Debug, Parser)]
#[command(version, about = "Runs local EVM transaction simulations")]
struct Cli {
    /// Simulation mode to run.
    #[command(subcommand)]
    command: Commands,

    /// Chain to simulate against, such as ethereum, base, optimism, or arbitrum.
    #[arg(long)]
    chain: String,

    /// HTTPS Ethereum RPC URL. HTTPS RPC is recommended.
    #[arg(long)]
    rpc_url: Option<String>,

    /// Environment variable that contains the Ethereum RPC URL.
    #[arg(long, default_value_t = String::from("RPC_URL"))]
    rpc_url_env: String,

    /// Maximum prior transactions to replay exactly before falling back to approximate mode.
    #[arg(long)]
    max_prior_txs: Option<u64>,

    /// Skip interactive confirmation prompts.
    #[arg(long)]
    yes: bool,

    /// Print compact human-readable output without extra formatting.
    #[arg(long, conflicts_with = "json_output")]
    raw_output: bool,

    /// Print machine-readable JSON output.
    #[arg(long, conflicts_with = "raw_output")]
    json_output: bool,

    /// Set log verbosity. Accepts trace, debug, info, warn, and error.
    #[arg(long, default_value_t = String::from("info"))]
    log_level: String,

    /// Suppress all logs except errors and final simulation output.
    #[arg(long)]
    quiet: bool,
}

fn setup_logging(cli: &Cli) {
    let level = if cli.quiet {
        tracing::Level::ERROR
    } else {
        parse_log_level(&cli.log_level)
    };

    // --quiet suppresses all logs except errors; final diff output should be printed normally.
    tracing_subscriber::fmt()
        .with_max_level(level)
        .compact()
        .init();

    if level == tracing::Level::TRACE {
        tracing::debug!("trace-level logs are reserved for trie traversal");
    }
}

fn parse_log_level(log_level: &str) -> tracing::Level {
    match log_level {
        "trace" => tracing::Level::TRACE,
        "debug" => tracing::Level::DEBUG,
        "info" => tracing::Level::INFO,
        "warn" => tracing::Level::WARN,
        "error" => tracing::Level::ERROR,
        other => {
            eprintln!("invalid log level: {other}");
            eprintln!("expected one of: trace, debug, info, warn, error");
            std::process::exit(1);
        }
    }
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    dotenv().ok();

    let cli = Cli::parse();
    setup_logging(&cli);
    let chain_config = match ChainConfig::get_config(&cli.chain.to_ascii_lowercase()) {
        Some(config) => config,
        None => {
            tracing::error!("Chain does not exist. Reverting...");
            std::process::exit(2);
        }
    };

    let rpc_url = {
        if let Some(url) = cli.rpc_url {
            url
        } else {
            match env::var(&cli.rpc_url_env) {
                Ok(url) => url,
                Err(_) => {
                    tracing::error!("RPC URL missing");
                    tracing::error!(
                        "{}",
                        format!(
                            "set {0} in your environment or pass --rpc-url",
                            &cli.rpc_url_env
                        )
                    );
                    std::process::exit(4);
                }
            }
        }
    };

    let max_prior_txs = if let Some(max) = cli.max_prior_txs {
        max
    } else {
        chain_config.default_max_prior_txs
    };

    tracing::info!(
        chain = chain_config.short_name,
        chain_id = chain_config.chain_id,
        native_token = chain_config.native_token_symbol,
        "minimal setup cli"
    );

    let provider = get_provider(rpc_url.as_str()).await?;

    handle_subcommands(&cli.command, &chain_config, provider, max_prior_txs, cli.raw_output, cli.json_output, cli.quiet).await?;

    Ok(())
}
