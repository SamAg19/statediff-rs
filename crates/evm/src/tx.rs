use alloy_eips::Typed2718;
use alloy_rpc_types::{Transaction, TransactionTrait};
use revm::context::{TxEnv, tx::TxEnvBuilder};

use crate::error::EvmError;

pub fn build_tx_env(tx: Transaction) -> Result<TxEnv, EvmError> {
    let mut tx_env_builder = TxEnvBuilder::new();
    tx_env_builder = tx_env_builder.tx_type(Some(tx.ty()));
    tx_env_builder = tx_env_builder.caller(tx.inner.signer());
    tx_env_builder = tx_env_builder.gas_limit(tx.gas_limit());
    tx_env_builder = tx_env_builder.gas_price(tx.max_fee_per_gas());
    tx_env_builder = tx_env_builder.kind(tx.kind());
    tx_env_builder = tx_env_builder.value(tx.value());
    tx_env_builder = tx_env_builder.data(tx.input().clone());
    tx_env_builder = tx_env_builder.nonce(tx.nonce());
    tx_env_builder = tx_env_builder.chain_id(tx.chain_id());

    if let Some(list) = tx.access_list() {
        tx_env_builder = tx_env_builder.access_list(list.clone());
    }

    tx_env_builder = tx_env_builder.gas_priority_fee(tx.max_priority_fee_per_gas());

    if let Some(hashes) = tx.blob_versioned_hashes() {
        tx_env_builder = tx_env_builder.blob_hashes(hashes.to_vec());
    }

    if let Some(max_fee) = tx.max_fee_per_blob_gas() {
        tx_env_builder = tx_env_builder.max_fee_per_blob_gas(max_fee);
    }

    if let Some(auth_list) = tx.authorization_list() {
        tx_env_builder = tx_env_builder.authorization_list_signed(auth_list.to_vec());
    }

    tx_env_builder.build().map_err(EvmError::TxEnvBuild)
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloy_consensus::{Signed, TxEip1559, TxEnvelope, TxLegacy, transaction::Recovered};
    use alloy_primitives::{Address, B256, Bytes, Signature, TxKind, U256};
    use alloy_rpc_types::{AccessList, Transaction};

    const CALLER: Address = Address::repeat_byte(0x11);
    const TARGET: Address = Address::repeat_byte(0x22);

    fn rpc_transaction(inner: TxEnvelope, caller: Address) -> Transaction {
        Transaction {
            inner: Recovered::new_unchecked(inner, caller),
            block_hash: None,
            block_number: None,
            transaction_index: None,
            effective_gas_price: None,
            block_timestamp: None,
        }
    }

    fn legacy_transaction(to: TxKind) -> Transaction {
        let tx = TxLegacy {
            chain_id: Some(1),
            nonce: 7,
            gas_price: 20,
            gas_limit: 21_000,
            to,
            value: U256::from(42),
            input: Bytes::from(vec![0x01, 0x02]),
        };
        let signed = Signed::new_unchecked(tx, Signature::test_signature(), B256::ZERO);
        rpc_transaction(TxEnvelope::Legacy(signed), CALLER)
    }

    fn eip1559_transaction() -> Transaction {
        let tx = TxEip1559 {
            chain_id: 1,
            nonce: 9,
            gas_limit: 50_000,
            max_fee_per_gas: 30,
            max_priority_fee_per_gas: 2,
            to: TxKind::Call(TARGET),
            value: U256::from(100),
            access_list: AccessList::default(),
            input: Bytes::from(vec![0x03, 0x04]),
        };
        let signed = Signed::new_unchecked(tx, Signature::test_signature(), B256::ZERO);
        rpc_transaction(TxEnvelope::Eip1559(signed), CALLER)
    }

    #[test]
    fn legacy_transaction_maps_basic_fields() {
        let tx_env = build_tx_env(legacy_transaction(TxKind::Call(TARGET)))
            .expect("legacy transaction should convert");

        assert_eq!(tx_env.tx_type, 0);
        assert_eq!(tx_env.caller, CALLER);
        assert_eq!(tx_env.gas_price, 20);
        assert_eq!(tx_env.nonce, 7);
        assert_eq!(tx_env.value, U256::from(42));
        assert_eq!(tx_env.kind, TxKind::Call(TARGET));
        assert_eq!(tx_env.gas_priority_fee, None);
        assert!(tx_env.access_list.0.is_empty());
    }

    #[test]
    fn eip1559_transaction_maps_fee_fields() {
        let tx_env =
            build_tx_env(eip1559_transaction()).expect("EIP-1559 transaction should convert");

        assert_eq!(tx_env.tx_type, 2);
        assert_eq!(tx_env.gas_price, 30);
        assert_eq!(tx_env.gas_priority_fee, Some(2));
    }

    #[test]
    fn contract_creation_transaction_uses_create_kind() {
        let tx_env =
            build_tx_env(legacy_transaction(TxKind::Create)).expect("create tx should convert");

        assert_eq!(tx_env.kind, TxKind::Create);
    }
}
