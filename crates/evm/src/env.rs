use alloy_primitives::U256;
use alloy_rpc_types::Block;
use revm::{
    context::{BlockEnv, CfgEnv},
    context_interface::block::BlobExcessGasAndPrice,
    primitives::{
        eip4844::{BLOB_BASE_FEE_UPDATE_FRACTION_CANCUN, BLOB_BASE_FEE_UPDATE_FRACTION_PRAGUE},
        hardfork::SpecId,
    },
};

use crate::{chain::ChainConfig, error::EvmError};

pub fn build_block_env(block: &Block, config: &ChainConfig) -> Result<BlockEnv, EvmError> {
    let number = block.number();
    let timestamp = block.header.timestamp;
    let spec = config.spec_for_block(number, timestamp)?;

    let blob_excess_gas_and_price = if let Some(excess_blob_gas) = block.header.excess_blob_gas {
        if spec >= SpecId::PRAGUE {
            Some(BlobExcessGasAndPrice::new(
                excess_blob_gas,
                BLOB_BASE_FEE_UPDATE_FRACTION_PRAGUE,
            ))
        } else if spec == SpecId::CANCUN {
            Some(BlobExcessGasAndPrice::new(
                excess_blob_gas,
                BLOB_BASE_FEE_UPDATE_FRACTION_CANCUN,
            ))
        } else {
            return Err(EvmError::InvalidBlobValue);
        }
    } else {
        None
    };

    let prevrandao = if spec >= SpecId::MERGE {
        Some(block.header.inner.mix_hash)
    } else {
        None
    };

    let basefee = if let Some(fee) = block.header.base_fee_per_gas {
        fee
    } else {
        return Err(EvmError::MissingBlockField("base_fee_per_gas"));
    };

    Ok(BlockEnv {
        number: U256::from(number),
        beneficiary: block.header.beneficiary,
        timestamp: U256::from(timestamp),
        gas_limit: block.header.gas_limit,
        basefee,
        difficulty: block.header.difficulty,
        prevrandao,
        blob_excess_gas_and_price,
        slot_num: 0,
    })
}

pub fn build_cfg_env(config: &ChainConfig, spec: &SpecId) -> CfgEnv {
    let mut cfg_env = CfgEnv::new_with_spec(*spec);
    cfg_env.chain_id = config.chain_id;
    cfg_env.tx_chain_id_check = true;

    cfg_env
}
