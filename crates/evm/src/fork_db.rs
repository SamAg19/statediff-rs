use alloy_network::Ethereum;
use alloy_provider::DynProvider;
use alloy_rpc_types::BlockId;
use revm::{
    Context,
    context::{BlockEnv, CfgEnv},
    database::{AlloyDB, CacheDB, WrapDatabaseAsync},
    handler::MainnetContext,
};

use crate::error::EvmError;

pub type ForkDB = CacheDB<WrapDatabaseAsync<AlloyDB<Ethereum, DynProvider>>>;

pub fn create_fork_db(provider: DynProvider, block_id: BlockId) -> Result<ForkDB, EvmError> {
    let alloy_db = AlloyDB::new(provider, block_id);
    let wrapped_db = WrapDatabaseAsync::new(alloy_db).ok_or(EvmError::NoTokioRuntime)?;

    Ok(CacheDB::new(wrapped_db))
}

/// Assembles the complete EVM context fortransaction replay.
///
/// Pipeline:
/// RPC URL -> provider -> fetch block -> build `BlockEnv` + `CfgEnv`
///         -> create `ForkDB` -> build EVM context -> `context.build_mainnet()`
///
/// This only wires together the fork database and execution environment. It
/// does not execute or validate any transaction.
pub fn build_evm_context(
    fork_db: ForkDB,
    block_env: BlockEnv,
    cfg_env: CfgEnv,
) -> MainnetContext<ForkDB> {
    Context::new(fork_db, cfg_env.spec)
        .modify_cfg_chained(|cfg| *cfg = cfg_env)
        .modify_block_chained(|block| *block = block_env)
}
