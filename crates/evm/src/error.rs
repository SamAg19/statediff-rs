use revm::{
    context::{result::EVMError, tx::TxEnvBuildError},
    database::AlloyDBError,
};
use thiserror::Error;

#[derive(Debug, Error)]
pub enum ChainError {
    #[error("No supported spec for pre-london block")]
    UnsupportedSpecForBlock,
}

#[derive(Debug, Error)]
pub enum EvmError {
    #[error(transparent)]
    Chain(#[from] ChainError),

    #[error("block environment construction failed")]
    UnsupportedBlock,

    #[error("block field: {0} was absent")]
    MissingBlockField(&'static str),

    #[error("WrapDatabaseAsync construction failed")]
    NoTokioRuntime,

    #[error("Invalid blob value received based on spec")]
    InvalidBlobValue,

    #[error(
        "exact replay threshold exceeded: target transaction index {tx_index} is greater than the configured max prior transaction threshold {max_prior_txs}. Choose a replay mode explicitly: rerun with --exact-replay-mode to replay all prior transactions, or --approx-replay-mode to run approximate replay. The tool will not silently fall back."
    )]
    ReplayThresholdExceeded { tx_index: u64, max_prior_txs: u64 },
    #[error("Received tx not yet confirmed")]
    TransactionPending,

    #[error("prior transaction {index} failed: {reason}")]
    PriorTransactionFailed { index: usize, reason: String },

    #[error(
        "failed to extract call trace root frame after execution; inspector frame stack ended in an unexpected state, likely due to mismatched call/call_end hooks"
    )]
    TraceExtraction,

    #[error(transparent)]
    TxEnvBuild(#[from] TxEnvBuildError),

    #[error(transparent)]
    EVM(#[from] EVMError<AlloyDBError>),
}
