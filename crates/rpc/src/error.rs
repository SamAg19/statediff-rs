use alloy_provider::transport::TransportError;
use thiserror::Error;

#[derive(Error, Debug)]
pub enum RpcError {
    #[error("malformed or non-HTTP(S) URL")]
    InvalidRpcUrl,

    #[error("requested block does not exist")]
    BlockNotFound,

    #[error("Block number fetching failed")]
    BlockNumberNotFetched(#[source] TransportError),

    #[error("Receipt not found for a known transaction hash")]
    ReceiptNotFound,

    #[error("Transaction hash not found")]
    TransactionNotFound,

    #[error("Transaction is mined but the block data it references is unavailable")]
    MissingBlockData,

    #[error("Transaction exists but has not been mined yet")]
    TransactionPending,

    #[error(transparent)]
    Transport(#[from] TransportError)
}