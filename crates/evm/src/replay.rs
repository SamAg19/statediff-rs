use alloy_eips::BlockNumberOrTag;
use alloy_network::TransactionResponse;
use alloy_provider::DynProvider;
use alloy_rpc_types::{Block, BlockId, Transaction};
use revm::{ExecuteCommitEvm, InspectEvm, MainBuilder};
use std::time::Instant;

use crate::{
    CallTraceInspector,
    chain::ChainConfig,
    env::{build_block_env, build_cfg_env},
    error::EvmError,
    finalize_root_frame,
    fork_db::{build_evm_context, create_fork_db},
    gas_profile,
    result::{ReplayMode, SimulationResult, StorageWrite, build_simulation_result},
    tx::build_tx_env,
};

pub fn extract_storage_writes(state: &revm::state::EvmState) -> Vec<StorageWrite> {
    let mut writes = Vec::new();
    for (address, account) in state {
        for (slot_key, slot) in account.changed_storage_slots() {
            writes.push(StorageWrite {
                address: *address,
                slot: alloy_primitives::B256::from(slot_key.to_be_bytes::<32>()),
                before: slot.original_value,
                after: slot.present_value,
            });
        }
    }
    writes
}

pub fn replay_mode_resolution(
    approx_replay_mode: bool,
    exact_replay_mode: bool,
    transaction_index: u64,
    max_prior_txs: u64,
) -> Result<ReplayMode, EvmError> {
    if approx_replay_mode {
        return Ok(ReplayMode::Approximate);
    }

    if exact_replay_mode || transaction_index == 0 || transaction_index <= max_prior_txs {
        return Ok(ReplayMode::Exact);
    }

    Err(EvmError::ReplayThresholdExceeded {
        tx_index: transaction_index,
        max_prior_txs,
    })
}

pub fn approx_replay(
    provider: DynProvider,
    config: ChainConfig,
    target_block: Block,
    target_tx: Transaction,
) -> Result<SimulationResult, EvmError> {
    let tx_index = target_tx.transaction_index;
    let tx_hash = target_tx.tx_hash();

    let block_env = build_block_env(&target_block, &config)?;
    let spec = config.spec_for_block(target_block.number(), target_block.header.timestamp)?;
    let cfg_env = build_cfg_env(&config, &spec);

    let block_id = BlockId::Number(BlockNumberOrTag::Number(target_block.number() - 1));
    let fork_db = create_fork_db(provider, block_id)?;

    let context = build_evm_context(fork_db, block_env, cfg_env);
    let tx_env = build_tx_env(target_tx)?;
    let inspector = CallTraceInspector::new();
    let mut evm = context.build_mainnet_with_inspector(inspector);

    let output = evm.inspect_tx(tx_env)?;

    let storage_writes = extract_storage_writes(&output.state);
    let opcode_records = evm.inspector.take_opcode_records();

    let mut root_frame = evm
        .inspector
        .take_root_frame()
        .ok_or(EvmError::TraceExtraction)?;

    finalize_root_frame(&mut root_frame, &output.result);

    let mut simulation_result = build_simulation_result(output.result);
    simulation_result.gas_profile = Some(gas_profile::build_gas_profile(
        &opcode_records,
        &root_frame,
        simulation_result.gas_used,
    ));
    simulation_result.root_frame = Some(root_frame);
    simulation_result.storage_writes = storage_writes;

    simulation_result.replay_metadata.mode = ReplayMode::Approximate;
    simulation_result.replay_metadata.target_tx_hash = Some(tx_hash);
    simulation_result.replay_metadata.target_block_number = Some(target_block.number());
    simulation_result.replay_metadata.target_tx_index = tx_index;
    simulation_result.replay_metadata.prior_txs_replayed = 0;

    Ok(simulation_result)
}

pub fn exact_replay(
    provider: DynProvider,
    config: ChainConfig,
    target_block: Block,
    target_tx: Transaction,
    prior_txs: Vec<Transaction>,
    progress_fn: Option<&dyn Fn(usize, usize)>,
) -> Result<SimulationResult, EvmError> {
    let tx_index = target_tx.transaction_index;
    let tx_hash = target_tx.tx_hash();

    let block_env = build_block_env(&target_block, &config)?;
    let spec = config.spec_for_block(target_block.number(), target_block.header.timestamp)?;
    let cfg_env = build_cfg_env(&config, &spec);

    let block_id = BlockId::Number(BlockNumberOrTag::Number(target_block.number() - 1));
    let fork_db = create_fork_db(provider, block_id)?;

    let context = build_evm_context(fork_db, block_env, cfg_env);

    let tx_env = build_tx_env(target_tx)?;
    let inspector = CallTraceInspector::new();
    let mut evm = context.build_mainnet_with_inspector(inspector);

    let prior_txs_replayed = prior_txs.len();
    let start = Instant::now();
    for (i, tx) in prior_txs.into_iter().enumerate() {
        let mut prior_tx_env = build_tx_env(tx).map_err(|e| EvmError::PriorTransactionFailed {
            index: i,
            reason: format!("failed to build tx env: {e}"),
        })?;
        // Strip blob fields from prior transactions. Blob data is not available
        // during replay and blob gas validation can reject transactions that were
        // valid on-chain (block builders may bypass blob fee checks). The EVM
        // state effects are identical without blobs.
        if prior_tx_env.tx_type == 3 {
            prior_tx_env.tx_type = 2;
            prior_tx_env.blob_hashes.clear();
            prior_tx_env.max_fee_per_blob_gas = 0;
        }
        if let Err(e) = evm.transact_commit(prior_tx_env) {
            return Err(EvmError::PriorTransactionFailed {
                index: i,
                reason: format!("{e}"),
            });
        }
        if let Some(ref cb) = progress_fn {
            cb(i + 1, prior_txs_replayed);
        }
    }
    let duration = start.elapsed();

    evm.inspector.reset_for_target_tx();

    let output = evm.inspect_tx(tx_env)?;

    let storage_writes = extract_storage_writes(&output.state);
    let opcode_records = evm.inspector.take_opcode_records();

    let mut root_frame = evm
        .inspector
        .take_root_frame()
        .ok_or(EvmError::TraceExtraction)?;

    finalize_root_frame(&mut root_frame, &output.result);

    let mut simulation_result = build_simulation_result(output.result);
    simulation_result.gas_profile = Some(gas_profile::build_gas_profile(
        &opcode_records,
        &root_frame,
        simulation_result.gas_used,
    ));
    simulation_result.root_frame = Some(root_frame);
    simulation_result.storage_writes = storage_writes;

    simulation_result.replay_metadata.mode = ReplayMode::Exact;
    simulation_result.replay_metadata.target_tx_hash = Some(tx_hash);
    simulation_result.replay_metadata.target_block_number = Some(target_block.number());
    simulation_result.replay_metadata.target_tx_index = tx_index;
    simulation_result.replay_metadata.prior_txs_replayed = prior_txs_replayed as u64;
    simulation_result.replay_metadata.prior_replay_duration = Some(duration);

    Ok(simulation_result)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn approx_flag_overrides_everything() {
        assert!(matches!(
            replay_mode_resolution(true, false, 0, 200),
            Ok(ReplayMode::Approximate)
        ));
    }

    #[test]
    fn exact_flag_overrides_threshold() {
        assert!(matches!(
            replay_mode_resolution(false, true, 500, 200),
            Ok(ReplayMode::Exact)
        ));
    }

    #[test]
    fn default_first_in_block_is_exact() {
        assert!(matches!(
            replay_mode_resolution(false, false, 0, 200),
            Ok(ReplayMode::Exact)
        ));
    }

    #[test]
    fn default_within_threshold_is_exact() {
        assert!(matches!(
            replay_mode_resolution(false, false, 5, 200),
            Ok(ReplayMode::Exact)
        ));
    }

    #[test]
    fn default_at_threshold_boundary_is_exact() {
        assert!(matches!(
            replay_mode_resolution(false, false, 200, 200),
            Ok(ReplayMode::Exact)
        ));
    }

    #[test]
    fn default_exceeds_threshold_errors() {
        assert!(matches!(
            replay_mode_resolution(false, false, 201, 200),
            Err(EvmError::ReplayThresholdExceeded {
                tx_index: 201,
                max_prior_txs: 200
            })
        ));
    }

    #[test]
    fn default_zero_threshold_zero_index_is_exact() {
        assert!(matches!(
            replay_mode_resolution(false, false, 0, 0),
            Ok(ReplayMode::Exact)
        ));
    }

    #[test]
    fn default_zero_threshold_nonzero_index_errors() {
        assert!(matches!(
            replay_mode_resolution(false, false, 1, 0),
            Err(EvmError::ReplayThresholdExceeded {
                tx_index: 1,
                max_prior_txs: 0
            })
        ));
    }

    #[test]
    fn extract_storage_writes_captures_changed_slots() {
        use alloy_primitives::Address;
        use revm::state::{Account, EvmStorageSlot, TransactionId};

        let tx_id = TransactionId::ZERO;
        let mut state = revm::state::EvmState::default();

        let addr = Address::repeat_byte(0x01);
        let mut account = Account::default();
        let slot_key = alloy_primitives::U256::from(1);
        account.storage.insert(
            slot_key,
            EvmStorageSlot::new_changed(
                alloy_primitives::U256::from(100),
                alloy_primitives::U256::from(200),
                tx_id,
            ),
        );
        let unchanged_key = alloy_primitives::U256::from(2);
        account.storage.insert(
            unchanged_key,
            EvmStorageSlot::new(alloy_primitives::U256::from(50), tx_id),
        );
        state.insert(addr, account);

        let addr2 = Address::repeat_byte(0x02);
        state.insert(addr2, Account::default());

        let writes = extract_storage_writes(&state);
        assert_eq!(writes.len(), 1);
        assert_eq!(writes[0].address, addr);
        assert_eq!(writes[0].before, alloy_primitives::U256::from(100));
        assert_eq!(writes[0].after, alloy_primitives::U256::from(200));
    }
}
