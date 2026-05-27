use alloy_primitives::{B256, U256};
use alloy_rlp::{Decodable, Rlp};

use crate::{
    constants::{EMPTY_CODE_HASH, EMPTY_STORAGE_ROOT},
    error::DecodeError,
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AccountState {
    pub nonce: u64,
    pub balance: U256,
    pub storage_root: B256,
    pub code_hash: B256,
}

impl Default for AccountState {
    fn default() -> Self {
        Self {
            nonce: 0,
            balance: U256::ZERO,
            storage_root: EMPTY_STORAGE_ROOT,
            code_hash: EMPTY_CODE_HASH,
        }
    }
}

impl AccountState {
    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }
}

pub fn decode_account_state(bytes: &[u8]) -> Result<AccountState, DecodeError> {
    let mut rlp_decode = Rlp::new(bytes)?;

    let nonce = decode_next_required(&mut rlp_decode)?;
    let balance = decode_next_required(&mut rlp_decode)?;
    let storage_root = decode_next_required(&mut rlp_decode)?;
    let code_hash = decode_next_required(&mut rlp_decode)?;

    if rlp_decode.get_next::<Vec<u8>>()?.is_some() {
        return Err(DecodeError::TrailingBytes);
    }

    Ok(AccountState {
        nonce,
        balance,
        storage_root: B256::new(storage_root),
        code_hash: B256::new(code_hash),
    })
}

fn decode_next_required<T: Decodable>(rlp: &mut Rlp<'_>) -> Result<T, DecodeError> {
    rlp.get_next()?.ok_or(DecodeError::InvalidDecoding)
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloy_primitives::{b256, hex};

    #[test]
    fn default_account_state_is_empty() {
        assert!(AccountState::default().is_empty());
    }

    #[test]
    fn non_zero_balance_is_not_empty() {
        let account = AccountState {
            balance: U256::from(1),
            ..Default::default()
        };

        assert!(!account.is_empty());
    }

    #[test]
    fn non_zero_nonce_is_not_empty() {
        let account = AccountState {
            nonce: 1,
            ..Default::default()
        };

        assert!(!account.is_empty());
    }

    #[test]
    fn non_empty_storage_root_is_not_empty() {
        let account = AccountState {
            storage_root: B256::repeat_byte(1),
            ..Default::default()
        };

        assert!(!account.is_empty());
    }

    #[test]
    fn non_empty_code_hash_is_not_empty() {
        let account = AccountState {
            code_hash: B256::repeat_byte(1),
            ..Default::default()
        };

        assert!(!account.is_empty());
    }

    #[test]
    fn default_uses_empty_account_constants_not_derived_zeroes() {
        let account = AccountState::default();

        assert_eq!(account.nonce, 0);
        assert_eq!(account.balance, U256::ZERO);
        assert_eq!(account.storage_root, EMPTY_STORAGE_ROOT);
        assert_eq!(account.code_hash, EMPTY_CODE_HASH);
        assert_ne!(account.storage_root, B256::ZERO);
        assert_ne!(account.code_hash, B256::ZERO);
    }

    #[test]
    fn decodes_known_encoded_account_state() {
        let encoded = hex!(
            "f844010fa01111111111111111111111111111111111111111111111111111111111111111a02222222222222222222222222222222222222222222222222222222222222222"
        );

        let account = decode_account_state(&encoded).expect("valid account state should decode");

        assert_eq!(
            account,
            AccountState {
                nonce: 1,
                balance: U256::from(15),
                storage_root: b256!(
                    "0x1111111111111111111111111111111111111111111111111111111111111111"
                ),
                code_hash: b256!(
                    "0x2222222222222222222222222222222222222222222222222222222222222222"
                ),
            }
        );
    }

    #[test]
    fn decodes_encoded_default_empty_account_state() {
        let encoded = hex!(
            "f8448080a056e81f171bcc55a6ff8345e692c0f86e5b48e01b996cadc001622fb5e363b421a0c5d2460186f7233c927e7db2dcc703c0e500b653ca82273b7bfad8045d85a470"
        );

        let account = decode_account_state(&encoded).expect("default account state should decode");

        assert_eq!(account, AccountState::default());
        assert!(account.is_empty());
    }

    #[test]
    fn malformed_rlp_returns_error() {
        let malformed = hex!("f8448080");

        assert!(decode_account_state(&malformed).is_err());
    }

    #[test]
    fn wrong_list_length_returns_error() {
        let encoded = hex!(
            "f8458080a056e81f171bcc55a6ff8345e692c0f86e5b48e01b996cadc001622fb5e363b421a0c5d2460186f7233c927e7db2dcc703c0e500b653ca82273b7bfad8045d85a47080"
        );

        assert!(decode_account_state(&encoded).is_err());
    }

    #[test]
    fn short_storage_root_returns_error() {
        let encoded = hex!(
            "f84380809f11111111111111111111111111111111111111111111111111111111111111a0c5d2460186f7233c927e7db2dcc703c0e500b653ca82273b7bfad8045d85a470"
        );

        assert!(decode_account_state(&encoded).is_err());
    }

    #[test]
    fn short_code_hash_returns_error() {
        let encoded = hex!(
            "f8438080a056e81f171bcc55a6ff8345e692c0f86e5b48e01b996cadc001622fb5e363b4219f22222222222222222222222222222222222222222222222222222222222222"
        );

        assert!(decode_account_state(&encoded).is_err());
    }
}
