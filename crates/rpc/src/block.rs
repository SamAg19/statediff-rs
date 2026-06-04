use alloy_provider::{DynProvider, Provider};
use alloy_rpc_types::{Block, BlockNumberOrTag};

use crate::error::RpcError;



pub async fn get_block_by_number(provider: &DynProvider, block_number: u64, full: bool) -> Result<Block, RpcError> {
    if full {
        provider.get_block_by_number(BlockNumberOrTag::from(block_number)).full().await?.ok_or(RpcError::BlockNotFound)
    } else {
        provider.get_block_by_number(BlockNumberOrTag::from(block_number)).await?.ok_or(RpcError::BlockNotFound)
    }
}


pub async fn get_latest_block_number(provider: &DynProvider) -> Result<u64, RpcError> {
    provider.get_block_number().await.map_err(RpcError::BlockNumberNotFetched)
}
