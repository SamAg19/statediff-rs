use alloy_primitives::B256;
use alloy_provider::Provider;
use alloy_rpc_types::{Transaction, TransactionReceipt};

use crate::{RpcProvider, error::RpcError};

pub async fn get_transaction_by_hash(provider: &RpcProvider ,tx_hash: B256) -> Result<Transaction, RpcError> {
    if let Some(tx) = provider.get_transaction_by_hash(tx_hash).await? {
        if tx.block_number.is_none() {
            return Err(RpcError::TransactionPending)
        }
        Ok(tx)
    } else {
        Err(RpcError::TransactionNotFound)
    }
}

pub async fn get_transaction_receipt(provider: &RpcProvider ,tx_hash: B256) -> Result<TransactionReceipt, RpcError> {
    if let Some(tx) = provider.get_transaction_receipt(tx_hash).await? {
        if tx.block_number.is_none() {
            return Err(RpcError::TransactionPending)
        }
        Ok(tx)
    } else {
        Err(RpcError::ReceiptNotFound)
    }
}

