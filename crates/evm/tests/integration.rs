use std::{collections::HashMap, env, str::FromStr};

use alloy_primitives::{Address, B256, U256};
use alloy_rpc_types::BlockId;
use evm::{
    approx_replay,
    chain::ChainConfig,
    env::{build_block_env, build_cfg_env},
    exact_replay,
    fork_db::{build_evm_context, create_fork_db},
    result::{CallFrame, CallKind, ExecutionStatus, ReplayMode},
};
use revm::{Database, handler::MainBuilder};
use rpc::{
    RpcProvider, SignatureCache, block::get_block_by_number, get_provider,
    get_transaction_by_hash, get_transaction_receipt,
};

const WETH_ADDRESS: &str = "0xC02aaA39b223FE8D0A0e5C4F27eAD9083C756Cc2";
const RECENT_BLOCK: u64 = 20_000_000;
const LAST_PRE_MERGE_BLOCK: u64 = 15_537_393;
const REVERTED_TX_HASH: &str = "0x456d8656b5e573831313bb92c2a0988048f4d8c093b5dfe99fe9c6030a01f2e3";
const FIRST_IN_BLOCK_SUCCESS_TX_HASH: &str =
    "0xb0aafc7d6145600562f72f1bd8c88b9cb64e3f1c8cb0d8aaeff536dff06c9042";
const PRIOR_REPLAY_TX_HASH: &str =
    "0xf72e8dae2de6888b84cb6086db4e4c2ab353fe07e5780d8d936ea3ae420d9ff5";
const ETH_TRANSFER_TX_HASH: &str =
    "0x3973655d5bde4a0ed9caab41ec3d43b5704fa9aeb48486d289d2ffc99f471ef1";
const CONTRACT_CREATION_TX_HASH: &str =
    "0xe6b9ee4e53ef1724b6843ddfa8a03727e7862bb77fc6d6db95b235a391be8418";
const INTERNAL_REVERT_TX_HASH: &str =
    "0xa5960ceff5b1cf8a11c27ae3b8fcaa32ebe4c4651fdb0a74f760a51d93f164d7";
const ERC20_TRANSFER_TX_HASH: &str =
    "0x7d759bc54164817be054b0942539abed53f854bc5dc339ee8bb22916fa0b0766";

async fn provider_from_env() -> RpcProvider {
    let rpc_url = env::var("RPC_URL").expect("RPC_URL must be set for ignored integration tests");
    get_provider(&rpc_url)
        .await
        .expect("failed to connect to RPC_URL")
}

fn ethereum_config() -> ChainConfig {
    ChainConfig::get_config("ethereum").expect("ethereum chain config must exist")
}

fn weth_address() -> Address {
    Address::from_str(WETH_ADDRESS).expect("WETH address must parse")
}

fn tx_hash(hash: &str) -> B256 {
    B256::from_str(hash).expect("transaction hash must parse")
}

fn has_reverted_descendant(frame: &CallFrame) -> bool {
    frame
        .children
        .iter()
        .any(|child| child.success == ExecutionStatus::Revert || has_reverted_descendant(child))
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "requires RPC_URL"]
async fn reads_weth_account_state() {
    let provider = provider_from_env().await;
    let mut db = create_fork_db(provider, BlockId::number(RECENT_BLOCK))
        .expect("failed to create fork database");

    let account = db
        .basic(weth_address())
        .expect("failed to read WETH account")
        .expect("WETH account should exist");

    let code = account.code.expect("WETH account should have loaded code");
    assert!(!code.is_empty(), "WETH code should be non-empty");
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "requires RPC_URL"]
async fn cached_storage_read_populates_cache() {
    let provider = provider_from_env().await;
    let mut db = create_fork_db(provider, BlockId::number(RECENT_BLOCK))
        .expect("failed to create fork database");
    let weth = weth_address();
    let slot = U256::ZERO;

    let first = db
        .storage(weth, slot)
        .expect("failed to read WETH storage slot");

    assert!(
        db.cache.accounts.contains_key(&weth),
        "account should be present in CacheDB after first storage read"
    );
    assert!(
        db.cache.accounts[&weth].storage.contains_key(&slot),
        "storage slot should be present in CacheDB after first read"
    );

    let second = db
        .storage(weth, slot)
        .expect("failed to read cached WETH storage slot");
    assert_eq!(first, second);
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "requires RPC_URL"]
async fn builds_block_env_for_recent_block() {
    let provider = provider_from_env().await;
    let block = get_block_by_number(&provider, RECENT_BLOCK, false)
        .await
        .expect("failed to fetch block");
    let block_env = build_block_env(&block, &ethereum_config()).expect("failed to build BlockEnv");

    assert_eq!(block_env.number, U256::from(RECENT_BLOCK));
    assert_ne!(block_env.beneficiary, Address::ZERO);
    assert!(block_env.basefee > 0);
    assert!(block_env.prevrandao.is_some());
    assert!(block_env.gas_limit > 0);
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "requires RPC_URL"]
async fn builds_block_env_for_pre_merge_block() {
    let provider = provider_from_env().await;
    let block = get_block_by_number(&provider, LAST_PRE_MERGE_BLOCK, false)
        .await
        .expect("failed to fetch block");
    let block_env = build_block_env(&block, &ethereum_config()).expect("failed to build BlockEnv");

    assert!(block_env.difficulty > U256::ZERO);
    assert!(block_env.prevrandao.is_none());
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "requires RPC_URL"]
async fn assembles_full_context() {
    let provider = provider_from_env().await;
    let block = get_block_by_number(&provider, RECENT_BLOCK, false)
        .await
        .expect("failed to fetch block");
    let config = ethereum_config();
    let spec = config
        .spec_for_block(block.number(), block.header.timestamp)
        .expect("failed to resolve hardfork spec");
    let block_env = build_block_env(&block, &config).expect("failed to build BlockEnv");
    let cfg_env = build_cfg_env(&config, &spec);
    let fork_db = create_fork_db(provider, BlockId::number(RECENT_BLOCK - 1))
        .expect("failed to create fork database");

    let context = build_evm_context(fork_db, block_env, cfg_env);
    let _evm = context.build_mainnet();
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "requires RPC_URL"]
async fn first_in_block_success_transaction_replays_exactly() {
    let provider = provider_from_env().await;
    let hash = tx_hash(FIRST_IN_BLOCK_SUCCESS_TX_HASH);
    let target_tx = get_transaction_by_hash(&provider, hash)
        .await
        .expect("failed to fetch first-in-block transaction");
    let receipt = get_transaction_receipt(&provider, hash)
        .await
        .expect("failed to fetch first-in-block transaction receipt");
    let target_block_number = target_tx
        .block_number
        .expect("first-in-block transaction should be mined");
    let target_block = get_block_by_number(&provider, target_block_number, true)
        .await
        .expect("failed to fetch target block with full transactions");

    assert_eq!(
        target_tx.transaction_index,
        Some(0),
        "fixture must be first in block"
    );
    assert!(receipt.status(), "fixture receipt should be successful");

    let result = exact_replay(
        provider,
        ethereum_config(),
        target_block,
        target_tx,
        Vec::new(),
        None,
    )
    .expect("exact replay should complete");

    assert!(matches!(result.status, ExecutionStatus::Success));
    assert_eq!(result.gas_used, receipt.gas_used);
    assert_eq!(
        matches!(result.status, ExecutionStatus::Success),
        receipt.status()
    );
    assert!(matches!(result.replay_metadata.mode, ReplayMode::Exact));
    assert_eq!(result.replay_metadata.prior_txs_replayed, 0);
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "requires RPC_URL"]
async fn known_reverted_transaction_replays_as_revert_in_approximate_mode() {
    let provider = provider_from_env().await;
    let hash = tx_hash(REVERTED_TX_HASH);
    let target_tx = get_transaction_by_hash(&provider, hash)
        .await
        .expect("failed to fetch reverted transaction");
    let receipt = get_transaction_receipt(&provider, hash)
        .await
        .expect("failed to fetch reverted transaction receipt");
    let target_block_number = target_tx
        .block_number
        .expect("reverted transaction should be mined");
    let target_block = get_block_by_number(&provider, target_block_number, false)
        .await
        .expect("failed to fetch target block");

    assert!(!receipt.status(), "fixture receipt should be reverted");

    let result = approx_replay(provider, ethereum_config(), target_block, target_tx)
        .expect("approximate replay should complete");

    assert!(matches!(result.status, ExecutionStatus::Revert));
    assert!(
        result
            .revert_data
            .as_ref()
            .is_some_and(|data| !data.is_empty()),
        "reverted transaction should populate revert data"
    );
    assert!(result.gas_used > 0);
    assert!(matches!(
        result.replay_metadata.mode,
        ReplayMode::Approximate
    ));
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "requires RPC_URL"]
async fn exact_replay_with_prior_transactions_tracks_count_duration_and_gas() {
    let provider = provider_from_env().await;
    let hash = tx_hash(PRIOR_REPLAY_TX_HASH);
    let target_tx = get_transaction_by_hash(&provider, hash)
        .await
        .expect("failed to fetch prior-replay transaction");
    let receipt = get_transaction_receipt(&provider, hash)
        .await
        .expect("failed to fetch prior-replay transaction receipt");
    let target_block_number = target_tx
        .block_number
        .expect("prior-replay transaction should be mined");
    let target_block = get_block_by_number(&provider, target_block_number, true)
        .await
        .expect("failed to fetch target block with full transactions");
    let tx_index = target_tx
        .transaction_index
        .expect("prior-replay transaction should have an index");

    assert_eq!(tx_index, 4, "fixture should have four prior transactions");

    let txs = target_block
        .transactions
        .clone()
        .try_into_transactions()
        .expect("target block should include full transactions");
    let prior_txs = txs[..tx_index as usize].to_vec();

    let result = exact_replay(
        provider,
        ethereum_config(),
        target_block,
        target_tx,
        prior_txs,
        None,
    )
    .expect("exact replay should complete");

    assert!(matches!(result.replay_metadata.mode, ReplayMode::Exact));
    assert_eq!(result.replay_metadata.prior_txs_replayed, tx_index);
    assert!(
        result
            .replay_metadata
            .prior_replay_duration
            .is_some_and(|duration| duration > std::time::Duration::ZERO),
        "prior replay duration should be recorded"
    );
    assert_eq!(result.gas_used, receipt.gas_used);
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "requires RPC_URL"]
async fn contract_call_produces_call_trace() {
    let provider = provider_from_env().await;
    let hash = tx_hash(FIRST_IN_BLOCK_SUCCESS_TX_HASH);
    let target_tx = get_transaction_by_hash(&provider, hash)
        .await
        .expect("failed to fetch contract-call transaction");
    let receipt = get_transaction_receipt(&provider, hash)
        .await
        .expect("failed to fetch contract-call transaction receipt");
    let target_block_number = target_tx
        .block_number
        .expect("contract-call transaction should be mined");
    let target_block = get_block_by_number(&provider, target_block_number, false)
        .await
        .expect("failed to fetch target block");

    let result = approx_replay(provider, ethereum_config(), target_block, target_tx)
        .expect("approximate replay should complete");
    let root_frame = result.root_frame.expect("root frame should be captured");

    assert_eq!(root_frame.kind, CallKind::Call);
    assert!(root_frame.gas_used > 0);
    assert_eq!(
        root_frame.success == ExecutionStatus::Success,
        receipt.status()
    );
    assert!(
        !root_frame.children.is_empty(),
        "contract call should capture internal child frames"
    );
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "requires RPC_URL"]
async fn eth_transfer_produces_root_frame_without_children() {
    let provider = provider_from_env().await;
    let hash = tx_hash(ETH_TRANSFER_TX_HASH);
    let target_tx = get_transaction_by_hash(&provider, hash)
        .await
        .expect("failed to fetch ETH transfer transaction");
    let target_block_number = target_tx
        .block_number
        .expect("ETH transfer transaction should be mined");
    let target_block = get_block_by_number(&provider, target_block_number, false)
        .await
        .expect("failed to fetch target block");

    let result = approx_replay(provider, ethereum_config(), target_block, target_tx)
        .expect("approximate replay should complete");
    let root_frame = result.root_frame.expect("root frame should be captured");

    assert!(root_frame.children.is_empty());
    assert_eq!(root_frame.kind, CallKind::Call);
    assert_eq!(root_frame.success, ExecutionStatus::Success);
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "requires RPC_URL"]
async fn contract_creation_produces_create_root_frame() {
    let provider = provider_from_env().await;
    let hash = tx_hash(CONTRACT_CREATION_TX_HASH);
    let target_tx = get_transaction_by_hash(&provider, hash)
        .await
        .expect("failed to fetch contract creation transaction");
    let target_block_number = target_tx
        .block_number
        .expect("contract creation transaction should be mined");
    let target_block = get_block_by_number(&provider, target_block_number, false)
        .await
        .expect("failed to fetch target block");

    let result = approx_replay(provider, ethereum_config(), target_block, target_tx)
        .expect("approximate replay should complete");
    let root_frame = result.root_frame.expect("root frame should be captured");

    assert_eq!(root_frame.kind, CallKind::Create);
    assert!(root_frame.created_address.is_some());
    assert_eq!(root_frame.code_address, root_frame.created_address);
    assert!(!root_frame.return_data.is_empty());
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "requires RPC_URL"]
async fn exact_replay_with_inspector_produces_correct_trace() {
    let provider = provider_from_env().await;
    let hash = tx_hash(FIRST_IN_BLOCK_SUCCESS_TX_HASH);
    let target_tx = get_transaction_by_hash(&provider, hash)
        .await
        .expect("failed to fetch exact trace transaction");
    let receipt = get_transaction_receipt(&provider, hash)
        .await
        .expect("failed to fetch exact trace transaction receipt");
    let target_block_number = target_tx
        .block_number
        .expect("exact trace transaction should be mined");
    let target_block = get_block_by_number(&provider, target_block_number, true)
        .await
        .expect("failed to fetch target block with full transactions");

    assert_eq!(
        target_tx.transaction_index,
        Some(0),
        "fixture should not require prior transactions"
    );

    let result = exact_replay(
        provider,
        ethereum_config(),
        target_block,
        target_tx,
        Vec::new(),
        None,
    )
    .expect("exact replay should complete");
    let root_frame = result.root_frame.expect("root frame should be captured");

    assert_eq!(result.gas_used, receipt.gas_used);
    assert_eq!(result.status == ExecutionStatus::Success, receipt.status());
    assert!(
        !root_frame.children.is_empty(),
        "inspector should capture internal child frames"
    );
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "requires RPC_URL"]
async fn reverted_internal_call_appears_in_trace() {
    let provider = provider_from_env().await;
    let hash = tx_hash(INTERNAL_REVERT_TX_HASH);
    let target_tx = get_transaction_by_hash(&provider, hash)
        .await
        .expect("failed to fetch internal-revert transaction");
    let receipt = get_transaction_receipt(&provider, hash)
        .await
        .expect("failed to fetch internal-revert transaction receipt");
    let target_block_number = target_tx
        .block_number
        .expect("internal-revert transaction should be mined");
    let target_block = get_block_by_number(&provider, target_block_number, true)
        .await
        .expect("failed to fetch target block with full transactions");
    let tx_index = target_tx
        .transaction_index
        .expect("internal-revert transaction should have an index");

    assert!(receipt.status(), "outer transaction fixture should succeed");

    let txs = target_block
        .transactions
        .clone()
        .try_into_transactions()
        .expect("target block should include full transactions");
    let prior_txs = txs[..tx_index as usize].to_vec();

    let result = exact_replay(
        provider,
        ethereum_config(),
        target_block,
        target_tx,
        prior_txs,
        None,
    )
    .expect("exact replay should complete");
    let root_frame = result.root_frame.expect("root frame should be captured");

    assert_eq!(root_frame.success, ExecutionStatus::Success);
    assert!(
        has_reverted_descendant(&root_frame),
        "trace should contain a reverted internal child frame"
    );
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "requires RPC_URL"]
async fn replay_and_decode_shows_transfer_in_trace() {
    let provider = provider_from_env().await;
    let hash = tx_hash(ERC20_TRANSFER_TX_HASH);
    let target_tx = get_transaction_by_hash(&provider, hash)
        .await
        .expect("failed to fetch ERC-20 transfer transaction");
    let target_block_number = target_tx
        .block_number
        .expect("transaction should be mined");
    let target_block = get_block_by_number(&provider, target_block_number, false)
        .await
        .expect("failed to fetch target block");

    let result = approx_replay(provider, ethereum_config(), target_block, target_tx)
        .expect("approximate replay should complete");
    let root_frame = result.root_frame.expect("root frame should be captured");

    let transfer_selector = [0xa9, 0x05, 0x9c, 0xbb];
    let selectors = root_frame.collect_selectors();
    assert!(
        selectors.contains(&transfer_selector),
        "ERC-20 transfer tx should contain the transfer selector 0xa9059cbb"
    );

    let mut cache = SignatureCache::new();
    cache.prefetch_selectors(selectors).await;
    let (signatures, _err_sigs, _event_sigs) = cache.into_maps();

    assert!(
        signatures.contains_key(&transfer_selector),
        "OpenChain should resolve the transfer selector"
    );

    let empty_err_sigs = std::collections::HashMap::new();
    let empty_event_sigs = std::collections::HashMap::new();
    let trace_output = output::trace::format_trace(&root_frame, &signatures, &empty_err_sigs, &empty_event_sigs, false);
    assert!(
        trace_output.contains("transfer"),
        "trace should show decoded 'transfer' function name, got:\n{trace_output}"
    );
}
