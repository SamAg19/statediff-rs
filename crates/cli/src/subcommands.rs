use std::collections::HashMap;
use std::io::IsTerminal;

use alloy_primitives::{Address, B256, Bytes};
use clap::{Subcommand, ValueEnum};
use cli::error::CliError;
use evm::{
    approx_replay,
    chain::ChainConfig,
    exact_replay, replay_mode_resolution,
    result::{ExecutionStatus, ReplayMode},
};
use indicatif::{ProgressBar, ProgressStyle};
use owo_colors::OwoColorize;
use rpc::{
    RpcProvider, SignatureCache, block::get_block_by_number, get_transaction_by_hash,
    get_transaction_receipt,
};

#[derive(Debug, Clone, Subcommand)]
pub enum Commands {
    /// Simulate an existing transaction by hash.
    Tx {
        /// Transaction hash to fetch and simulate.
        #[arg(long)]
        tx_hash: B256,

        /// Replay nearby state approximately instead of requiring exact prior transaction replay.
        #[arg(long, conflicts_with = "exact_replay_mode")]
        approx_replay_mode: bool,

        /// Replay prior transactions exactly before simulating the target transaction.
        #[arg(long, conflicts_with = "approx_replay_mode")]
        exact_replay_mode: bool,
    },

    /// Simulate a raw eth_call against the selected chain.
    Call {
        /// Address that sends the simulated call.
        #[arg(long)]
        sender: Address,

        /// Address that receives the simulated call.
        #[arg(long)]
        recipient: Address,

        /// Hex-encoded calldata for the simulated call.
        #[arg(long)]
        calldata: Bytes,

        /// Optional native token value to send with the call, in wei.
        #[arg(long)]
        value: Option<u128>,

        /// Hex-encoded state override payload to apply before the call.
        #[arg(long)]
        state_overrides: Bytes,
    },

    /// Simulate a bundle of transactions or calls from a file.
    Bundle {
        /// Path to the bundle input file.
        #[arg(long)]
        file: String,

        /// Whether bundle execution stops or continues when an item reverts.
        #[arg(long)]
        revert_behaviour: RevertBehaviour,

        /// Optional hex-encoded state override payload for the whole bundle.
        #[arg(long)]
        overrides: Option<Bytes>,
    },

    /// Estimate and report gas behavior for an existing transaction.
    Gas {
        /// Transaction hash to fetch and analyze for gas behavior.
        #[arg(long)]
        tx_hash: B256,

        /// Replay nearby state approximately instead of requiring exact prior transaction replay.
        #[arg(long, conflicts_with = "exact_replay_mode")]
        approx_replay_mode: bool,

        /// Replay prior transactions exactly before analyzing gas behavior.
        #[arg(long, conflicts_with = "approx_replay_mode")]
        exact_replay_mode: bool,
    },
}

#[derive(Debug, Clone, ValueEnum)]
pub enum RevertBehaviour {
    /// Stop bundle simulation as soon as any item reverts.
    StopOnRevert,

    /// Continue bundle simulation after reverted items.
    ContinueOnRevert,
}

pub async fn handle_subcommands(
    subcommand: &Commands,
    config: &ChainConfig,
    provider: RpcProvider,
    max_prior_txs: u64,
    raw_output: bool,
    json_output: bool,
    quiet: bool,
) -> Result<(), CliError> {
    let color = !json_output && output::supports_color();
    match subcommand {
        Commands::Tx {
            tx_hash,
            approx_replay_mode,
            exact_replay_mode,
        } => {
            if json_output {
                tracing::error!("JSON output not yet implemented");
                return Ok(());
            }

            let show_progress = !quiet && std::io::stderr().is_terminal();
            let spinner = if show_progress {
                let sp = ProgressBar::new_spinner();
                sp.set_style(
                    ProgressStyle::default_spinner()
                        .template("{spinner:.cyan} {msg}")
                        .unwrap(),
                );
                sp.enable_steady_tick(std::time::Duration::from_millis(100));
                sp.set_message("Fetching transaction...");
                Some(sp)
            } else {
                None
            };

            let target_tx = get_transaction_by_hash(&provider, *tx_hash).await?;
            if let Some(ref sp) = spinner {
                sp.set_message("Fetching receipt...");
            }
            let receipt = get_transaction_receipt(&provider, *tx_hash).await?;
            let tx_index = target_tx.transaction_index.unwrap();
            let replay_mode = replay_mode_resolution(
                *approx_replay_mode,
                *exact_replay_mode,
                tx_index,
                max_prior_txs,
            )?;

            let simulation_result = match replay_mode {
                ReplayMode::Approximate => {
                    if let Some(ref sp) = spinner {
                        sp.set_message("Fetching block...");
                    }
                    let target_block =
                        get_block_by_number(&provider, target_tx.block_number.unwrap(), false)
                            .await?;
                    if let Some(ref sp) = spinner {
                        sp.set_message("Replaying transaction...");
                    }
                    let result = approx_replay(provider, *config, target_block, target_tx)?;
                    if let Some(sp) = spinner {
                        sp.finish_and_clear();
                    }
                    result
                }
                ReplayMode::Exact => {
                    if let Some(ref sp) = spinner {
                        sp.set_message("Fetching block...");
                    }
                    let target_block =
                        get_block_by_number(&provider, target_tx.block_number.unwrap(), true)
                            .await?;

                    let txs = target_block
                        .transactions
                        .clone()
                        .try_into_transactions()
                        .map_err(|_| CliError::MissingFullTransactions)?;

                    let tx_index: usize = tx_index
                        .try_into()
                        .map_err(|_| CliError::MissingFullTransactions)?;
                    let prior_txs = txs[..tx_index].to_vec();

                    if let Some(sp) = spinner {
                        sp.finish_and_clear();
                    }

                    let progress_cb: Option<Box<dyn Fn(usize, usize)>> = if show_progress {
                        let pb = ProgressBar::new(prior_txs.len() as u64);
                        pb.set_style(
                            ProgressStyle::default_bar()
                                .template("{spinner:.cyan} Replaying prior txs [{bar:30.cyan/dim}] {pos}/{len}")
                                .unwrap()
                                .progress_chars("█▓░"),
                        );
                        Some(Box::new(move |current, _total| {
                            pb.set_position(current as u64);
                            if current == _total {
                                pb.finish_and_clear();
                            }
                        }))
                    } else {
                        None
                    };

                    exact_replay(
                        provider,
                        *config,
                        target_block,
                        target_tx,
                        prior_txs,
                        progress_cb.as_deref(),
                    )?
                }
            };

            let (signatures, error_signatures, event_signatures) =
                if let Some(ref root_frame) = simulation_result.root_frame {
                    let selectors = root_frame.collect_selectors();
                    let revert_selectors = root_frame.collect_revert_selectors();
                    let event_topics = root_frame.collect_event_topics();
                    let mut all_revert_selectors = revert_selectors;
                    if let Some(ref revert_data) = simulation_result.revert_data {
                        if revert_data.len() >= 4 {
                            if let Ok(sel) = revert_data[..4].try_into() {
                                let sel: [u8; 4] = sel;
                                if !all_revert_selectors.contains(&sel) {
                                    all_revert_selectors.push(sel);
                                }
                            }
                        }
                    }
                    let total = selectors.len() + all_revert_selectors.len() + event_topics.len();
                    if total > 0 {
                        let sig_spinner = if show_progress {
                            let sp = ProgressBar::new_spinner();
                            sp.set_style(
                                ProgressStyle::default_spinner()
                                    .template("{spinner:.cyan} {msg}")
                                    .unwrap(),
                            );
                            sp.enable_steady_tick(std::time::Duration::from_millis(100));
                            sp.set_message(format!(
                                "Resolving {total} signatures..."
                            ));
                            Some(sp)
                        } else {
                            None
                        };
                        let mut cache = SignatureCache::new();
                        cache.prefetch_selectors(selectors).await;
                        cache.prefetch_error_selectors(all_revert_selectors).await;
                        cache.prefetch_event_topics(event_topics).await;
                        if let Some(sp) = sig_spinner {
                            sp.finish_and_clear();
                        }
                        cache.into_maps()
                    } else {
                        (HashMap::new(), HashMap::new(), HashMap::new())
                    }
                } else {
                    (HashMap::new(), HashMap::new(), HashMap::new())
                };

            match simulation_result.status {
                ExecutionStatus::Revert => {
                    let label = if color {
                        "Transaction REVERTED".red().to_string()
                    } else {
                        "Transaction REVERTED".to_string()
                    };
                    if let Some(ref data) = simulation_result.revert_data {
                        if !data.is_empty() {
                            let revert_sel: Option<[u8; 4]> = data.get(..4).and_then(|s| s.try_into().ok());
                            let err_candidates = revert_sel.and_then(|s| error_signatures.get(&s));
                            let decoded = decode::revert::decode_revert(data, err_candidates.map(|v| v.as_slice()));
                            println!("{label}: {decoded}");
                            println!("  Revert data: {} bytes", data.len());
                            let truncated = &data[..data.len().min(64)];
                            let hex = Bytes::copy_from_slice(truncated);
                            let suffix = if data.len() > 64 { "..." } else { "" };
                            println!("  {hex}{suffix}");
                        } else {
                            println!("{label} (no reason provided)");
                        }
                    } else {
                        println!("{label} (no reason provided)");
                    }
                    println!();
                }
                ExecutionStatus::Halt => {
                    let label = if color {
                        "Transaction HALTED".red().to_string()
                    } else {
                        "Transaction HALTED".to_string()
                    };
                    println!("{label}");
                    println!();
                }
                ExecutionStatus::Success => {}
            }

            if let Some(ref root_frame) = simulation_result.root_frame {
                let trace = output::trace::format_trace(root_frame, &signatures, &error_signatures, &event_signatures, color);
                println!("{trace}");
            } else {
                println!("(no call trace available)");
            }

            if !raw_output {
                println!("────────────────────────────────────────");
            }

            let summary = output::summary::format_summary(&simulation_result, Some(&receipt), color);
            println!("{summary}");

            if let Some(ref gas_profile) = simulation_result.gas_profile {
                if !raw_output {
                    println!("────────────────────────────────────────");
                }
                let gas_output = output::gas_profile::format_gas_profile(gas_profile, color);
                println!("{gas_output}");
            }

            Ok(())
        }
        Commands::Call {
            sender,
            recipient,
            calldata,
            value,
            state_overrides,
        } => {
            let value = match value {
                Some(x) => *x,
                None => 0,
            };
            Ok(())
        }
        Commands::Bundle {
            file,
            revert_behaviour,
            overrides,
        } => todo!(),
        Commands::Gas {
            tx_hash,
            approx_replay_mode,
            exact_replay_mode,
        } => todo!(),
    }
}

