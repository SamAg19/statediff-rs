use evm::error::{ChainError, EvmError};
use rpc::error::RpcError;
use thiserror::Error;

#[derive(Debug, Error)]
pub enum CliError {
    #[error(transparent)]
    Rpc(#[from] RpcError),

    #[error(transparent)]
    Chain(#[from] ChainError),

    #[error(transparent)]
    Evm(#[from] EvmError),

    #[error(
        "target block did not include full transactions; cannot extract prior transactions for exact replay"
    )]
    MissingFullTransactions,
}
