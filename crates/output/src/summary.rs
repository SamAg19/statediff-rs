use alloy_rpc_types::TransactionReceipt;
use evm::result::{ExecutionStatus, ReplayMode, SimulationResult};
use owo_colors::OwoColorize;

pub fn format_summary(
    result: &SimulationResult,
    receipt: Option<&TransactionReceipt>,
    color: bool,
) -> String {
    let mut buf = String::new();

    // Transaction header
    buf.push_str("── Transaction ──\n");
    if let Some(hash) = result.replay_metadata.target_tx_hash {
        buf.push_str(&format!("  Hash:      {hash}\n"));
    }
    if let Some(block) = result.replay_metadata.target_block_number {
        buf.push_str(&format!("  Block:     {block}\n"));
    }
    if let Some(index) = result.replay_metadata.target_tx_index {
        buf.push_str(&format!("  Tx Index:  {index}\n"));
    }
    buf.push_str(&format!("  Replay:    {}\n", result.replay_metadata.mode));

    // Execution result
    buf.push_str("\n── Execution ──\n");
    let status_str = result.status.to_string();
    let status_display = match result.status {
        ExecutionStatus::Success => colorize(&status_str, |s| s.green().to_string(), color),
        ExecutionStatus::Revert | ExecutionStatus::Halt => {
            colorize(&status_str, |s| s.red().to_string(), color)
        }
    };
    buf.push_str(&format!("  Status:      {status_display}\n"));
    buf.push_str(&format!("  Gas Used:    {}\n", result.gas_used));

    let return_len = result.return_data.len();
    buf.push_str(&format!(
        "  Return Data: {}\n",
        if return_len == 0 {
            "empty".to_string()
        } else {
            format!("{return_len} bytes")
        }
    ));

    if let Some(ref revert_data) = result.revert_data {
        buf.push_str(&format!("  Revert Data: {} bytes\n", revert_data.len()));
    }

    if let Some(addr) = result.created_address {
        buf.push_str(&format!("  Created:     {}\n", addr.to_checksum(None)));
    }

    // Receipt comparison
    if let Some(receipt) = receipt {
        buf.push_str("\n── Receipt Comparison ──\n");

        let receipt_gas = receipt.gas_used;
        if gas_matches(result.gas_used, receipt_gas) {
            let msg = format!("gas matches receipt ({receipt_gas})");
            buf.push_str(&format!(
                "  {} {}\n",
                colorize("✓", |s| s.green().to_string(), color),
                msg
            ));
        } else {
            let msg = format!(
                "gas mismatch: simulated {} vs receipt {receipt_gas}",
                result.gas_used
            );
            buf.push_str(&format!(
                "  {} {}\n",
                colorize("✗", |s| s.red().to_string(), color),
                msg
            ));
        }

        let receipt_success = receipt.status();
        if status_matches(result.status, receipt_success) {
            buf.push_str(&format!(
                "  {} status matches receipt\n",
                colorize("✓", |s| s.green().to_string(), color),
            ));
        } else {
            let msg = format!(
                "status mismatch: simulated {} vs receipt {}",
                result.status,
                if receipt_success { "success" } else { "failure" }
            );
            buf.push_str(&format!(
                "  {} {}\n",
                colorize("✗", |s| s.red().to_string(), color),
                msg
            ));
        }
    }

    // Replay metadata
    let meta = &result.replay_metadata;
    if meta.prior_txs_replayed > 0 || meta.prior_replay_duration.is_some() {
        buf.push_str("\n── Replay ──\n");
        if meta.prior_txs_replayed > 0 {
            buf.push_str(&format!(
                "  Prior Txs Replayed: {}\n",
                meta.prior_txs_replayed
            ));
        }
        if let Some(duration) = meta.prior_replay_duration {
            buf.push_str(&format!("  Prior Replay Time:  {duration:.2?}\n"));
        }
    }

    if matches!(meta.mode, ReplayMode::Approximate) {
        buf.push_str(&format!(
            "\n  {} approximate replay — gas, status, and logs may differ from the on-chain receipt\n",
            colorize("⚠", |s| s.yellow().to_string(), color),
        ));
    }

    // Trace statistics
    if let Some(ref root) = result.root_frame {
        buf.push_str("\n── Trace Stats ──\n");
        buf.push_str(&format!("  Call Frames:   {}\n", root.total_frame_count()));
        buf.push_str(&format!("  Create Frames: {}\n", root.create_frame_count()));
        buf.push_str(&format!(
            "  Contracts:     {}\n",
            root.unique_addresses().len()
        ));
        buf.push_str(&format!("  Logs:          {}\n", result.logs.len()));
        buf.push_str(&format!("  Storage Writes: {}\n", result.storage_writes.len()));
    }

    buf
}

pub fn gas_matches(simulated: u64, receipt_gas: u64) -> bool {
    simulated == receipt_gas
}

pub fn status_matches(simulated: ExecutionStatus, receipt_success: bool) -> bool {
    match simulated {
        ExecutionStatus::Success => receipt_success,
        ExecutionStatus::Revert | ExecutionStatus::Halt => !receipt_success,
    }
}

fn colorize(text: &str, color_fn: impl Fn(&str) -> String, enabled: bool) -> String {
    if enabled {
        color_fn(text)
    } else {
        text.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloy_primitives::Bytes;
    use evm::result::ReplayMetadata;

    fn make_simulation_result(mode: ReplayMode) -> SimulationResult {
        SimulationResult {
            status: ExecutionStatus::Success,
            gas_used: 21000,
            return_data: Bytes::new(),
            revert_data: None,
            created_address: None,
            logs: vec![],
            root_frame: None,
            storage_writes: vec![],
            gas_profile: None,
            replay_metadata: ReplayMetadata {
                mode,
                target_tx_hash: None,
                target_block_number: None,
                target_tx_index: None,
                prior_txs_replayed: 0,
                prior_replay_duration: None,
            },
        }
    }

    #[test]
    fn gas_matches_equal() {
        assert!(gas_matches(21000, 21000));
    }

    #[test]
    fn gas_matches_not_equal() {
        assert!(!gas_matches(21000, 21001));
    }

    #[test]
    fn status_matches_success_true() {
        assert!(status_matches(ExecutionStatus::Success, true));
    }

    #[test]
    fn status_matches_revert_true_is_false() {
        assert!(!status_matches(ExecutionStatus::Revert, true));
    }

    #[test]
    fn status_matches_revert_false_is_true() {
        assert!(status_matches(ExecutionStatus::Revert, false));
    }

    #[test]
    fn summary_without_receipt_has_no_comparison_section() {
        let result = make_simulation_result(ReplayMode::Exact);
        let output = format_summary(&result, None, false);
        assert!(!output.contains("Receipt Comparison"));
    }

    #[test]
    fn summary_approximate_mode_shows_warning() {
        let result = make_simulation_result(ReplayMode::Approximate);
        let output = format_summary(&result, None, false);
        assert!(output.contains("approximate replay"));
    }

    #[test]
    fn summary_shows_actual_storage_write_count() {
        use alloy_primitives::B256;
        use evm::result::StorageWrite;

        let mut result = make_simulation_result(ReplayMode::Exact);
        result.root_frame = Some(evm::result::CallFrame {
            depth: 0,
            kind: evm::result::CallKind::Call,
            caller: alloy_primitives::Address::ZERO,
            target: Some(alloy_primitives::Address::ZERO),
            code_address: Some(alloy_primitives::Address::ZERO),
            created_address: None,
            value: alloy_primitives::U256::ZERO,
            calldata: Bytes::new(),
            return_data: Bytes::new(),
            revert_data: None,
            gas_limit: 100_000,
            gas_used: 21_000,
            success: ExecutionStatus::Success,
            children: vec![],
            logs: vec![],
            storage_writes: vec![],
        });
        result.storage_writes = vec![
            StorageWrite {
                address: alloy_primitives::Address::ZERO,
                slot: B256::ZERO,
                before: alloy_primitives::U256::ZERO,
                after: alloy_primitives::U256::from(1),
            },
            StorageWrite {
                address: alloy_primitives::Address::ZERO,
                slot: B256::repeat_byte(0x01),
                before: alloy_primitives::U256::from(100),
                after: alloy_primitives::U256::from(200),
            },
            StorageWrite {
                address: alloy_primitives::Address::repeat_byte(0x02),
                slot: B256::ZERO,
                before: alloy_primitives::U256::from(50),
                after: alloy_primitives::U256::ZERO,
            },
        ];
        let output = format_summary(&result, None, false);
        assert!(
            output.contains("Storage Writes: 3"),
            "expected 'Storage Writes: 3', got: {output}"
        );
    }
}
