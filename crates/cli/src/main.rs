use alloy_primitives::{Address, B256};
use clap::Parser;
use dotenvy::dotenv;
use std::{env, str::FromStr};

#[derive(Debug, Parser)]
#[command(version, about = "Runs the state diff tracer")]
struct Cli {
    /// First block in the inclusive block range to diff.
    #[arg(long)]
    start_block: u64,

    /// Last block in the inclusive block range to diff.
    #[arg(long)]
    end_block: u64,

    /// Address to include in the diff. May be repeated to include multiple addresses.
    #[arg(long, short)]
    address: Vec<String>,

    /// Storage slot to include in the diff. Accepts up to 32 bytes and left-pads shorter values.
    #[arg(long, short)]
    slot: Vec<String>,

    /// HTTPS Ethereum RPC URL. HTTPS RPC is recommended.
    #[arg(long)]
    rpc_url: Option<String>,

    /// Alchemy API key used for auto-discovery. Alchemy debug/trace access is required.
    #[arg(long, default_value_t = String::from("ALCHEMY_API_KEY"))]
    alchemy_api_key_env: String,

    /// Alchemy network name used for auto-discovery. Alchemy debug/trace access is required.
    #[arg(long, env = "ALCHEMY_NETWORK", default_value_t = String::from("eth-mainnet"))]
    alchemy_network: String,

    /// Maximum proof and trace RPC requests per second.
    #[arg(long, default_value_t = 5)]
    rate_limit_rps: u64,

    /// Maximum number of blocks per auto-discovery trace request. Alchemy debug/trace access is required.
    #[arg(long, default_value_t = 50)]
    max_trace_blocks: u64,

    /// Skip interactive confirmation prompts.
    #[arg(long)]
    yes: bool,

    /// Directory where output files are written.
    #[arg(long, default_value_t = String::from("./"))]
    output_dir: String,

    /// Output format to write.
    #[arg(long, default_value_t = String::from("all"))]
    format: String,

    /// Include unchanged accounts and slots in the output.
    #[arg(long)]
    show_unchanged: bool,

    /// Include full fetched proof data in the output.
    #[arg(long)]
    full: bool,

    /// Only include contract accounts. Filters after proof fetching, so this does not reduce proof RPC cost.
    #[arg(long, conflicts_with = "only_eoa")]
    only_contracts: bool,

    /// Only include externally owned accounts. Filters after proof fetching, so this does not reduce proof RPC cost.
    #[arg(long, conflicts_with = "only_contracts")]
    only_eoa: bool,

    /// Accept the values trace, debug, info, warn, and error.
    #[arg(long, default_value_t = String::from("info"))]
    log_level: String,

    /// Suppress non-essential terminal output.
    #[arg(long)]
    quiet: bool,

    /// Skip cryptographic proof verification. Do not use for trusted output.
    #[arg(long)]
    no_verify: bool,
}

struct ParseError {
    input: String,
    reason: String,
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

fn parse_or_exit<T>(
    inputs: &[String],
    argument_name: &str,
    parse: impl Fn(&str) -> Result<T, String>,
) -> Vec<T> {
    let (values, errors) = parse_all(inputs, parse);
    if !errors.is_empty() {
        tracing::error!("CLI Validation Error");
        tracing::error!("Invalid {argument_name} argument(s):");
        for error in errors {
            tracing::error!("  {}: {}", error.input, error.reason);
        }
        std::process::exit(3);
    }

    values
}

fn parse_all<T>(
    inputs: &[String],
    parse: impl Fn(&str) -> Result<T, String>,
) -> (Vec<T>, Vec<ParseError>) {
    let mut values = Vec::new();
    let mut errors = Vec::new();

    for input in inputs {
        match parse(input) {
            Ok(value) => values.push(value),
            Err(reason) => errors.push(ParseError {
                input: input.clone(),
                reason,
            }),
        }
    }

    (values, errors)
}

fn parse_slot(input: &str) -> Result<B256, String> {
    let hex = validate_hex(input, "slot", HexLength::AtMost(64))?;

    B256::from_str(&format!("0x{hex:0>64}")).map_err(|err| err.to_string())
}

fn parse_address(input: &str) -> Result<Address, String> {
    let hex = validate_hex(input, "address", HexLength::Exact(40))?;

    let has_uppercase = hex.chars().any(|ch| ch.is_ascii_uppercase());
    let has_lowercase = hex.chars().any(|ch| ch.is_ascii_lowercase());

    if has_uppercase {
        if !input.starts_with("0x") {
            return Err("bare addresses must be lowercase hex".to_string());
        }

        return Address::parse_checksummed(input, None).map_err(|_| {
            if has_lowercase {
                "mixed-case address has an invalid EIP-55 checksum".to_string()
            } else {
                "uppercase non-checksummed address is not accepted; use lowercase or EIP-55 checksum"
                    .to_string()
            }
        });
    }

    Address::from_str(&format!("0x{hex}")).map_err(|err| err.to_string())
}

fn validate_hex(
    input: &str,
    value_name: &str,
    length: HexLength,
) -> Result<String, String> {
    if input.is_empty() {
        return Err(format!("empty {value_name}"));
    }

    let hex = input.strip_prefix("0x").unwrap_or(input);

    match length {
        HexLength::Exact(expected) => {
            if hex.len() != expected  {
                return Err(format!(
                    "wrong length: expected {expected} hex characters, got {}",
                    hex.len()
                ));
            }
        },
        HexLength::AtMost(max) => {
            if hex.len() > max {
                return Err(format!(
                    "wrong length: expected {max} or less hex characters, got {}",
                    hex.len()
                ));
            }
        }
    }

    if !hex.chars().all(|ch| ch.is_ascii_hexdigit()) {
        return Err("contains non-hex characters".to_string());
    }

    Ok(hex.to_string())
}

enum HexLength {
    Exact(usize),
    AtMost(usize),
}

fn main() {
    dotenv().ok();

    let cli = Cli::parse();
    setup_logging(&cli);

    let _addresses = parse_or_exit(&cli.address, "address", parse_address);
    let _slots = parse_or_exit(&cli.slot, "slot", parse_slot);

    if cli.start_block == cli.end_block {
        tracing::info!(
            "Start Block and End Block values are equal. Trace discovery will scan no blocks"
        )
    }

    if cli.start_block > cli.end_block {
        tracing::error!("CLI Validation Error");
        tracing::error!("Start Block is greater than end block");
        std::process::exit(2);
    }

    let _rpc_url = {
        if let Some(url) = cli.rpc_url {
            url
        } else {
            match env::var(&cli.alchemy_api_key_env) {
                Ok(url) => url,
                Err(_) => {
                    tracing::error!("RPC URL missing");
                    tracing::error!(
                        "{}",
                        format!(
                            "{0} variable name from .env file which is supported",
                            &cli.alchemy_api_key_env
                        )
                    );
                    tracing::error!("--rpc-url can be used as an override");
                    std::process::exit(4);
                }
            }
        }
    };
    
    let _alchemy_network = cli.alchemy_network;

    tracing::info!("Minimal setup cli");
}
