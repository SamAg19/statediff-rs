use alloy_provider::{DynProvider, Provider, ProviderBuilder};

use crate::error::RpcError;

pub type RpcProvider = DynProvider;

pub async fn get_provider(rpc_url: &str) -> Result<RpcProvider, RpcError> {
    if !rpc_url.starts_with("http://") && !rpc_url.starts_with("https://") {
        return Err(RpcError::InvalidRpcUrl);
    }

    let provider = ProviderBuilder::new()
        .connect(rpc_url)
        .await?
        .erased();

    Ok(provider)
}