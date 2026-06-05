use alloy_dyn_abi::{DynSolType, DynSolValue};

use crate::calldata::{format_sol_value, DecodedParam};

struct KnownReturn {
    signature: &'static str,
    return_types: &'static [&'static str],
}

static KNOWN_RETURNS: &[KnownReturn] = &[
    // ERC-20
    KnownReturn { signature: "balanceOf(address)", return_types: &["uint256"] },
    KnownReturn { signature: "totalSupply()", return_types: &["uint256"] },
    KnownReturn { signature: "allowance(address,address)", return_types: &["uint256"] },
    KnownReturn { signature: "decimals()", return_types: &["uint8"] },
    KnownReturn { signature: "name()", return_types: &["string"] },
    KnownReturn { signature: "symbol()", return_types: &["string"] },
    KnownReturn { signature: "transfer(address,uint256)", return_types: &["bool"] },
    KnownReturn { signature: "approve(address,uint256)", return_types: &["bool"] },
    KnownReturn { signature: "transferFrom(address,address,uint256)", return_types: &["bool"] },
    // ERC-721
    KnownReturn { signature: "ownerOf(uint256)", return_types: &["address"] },
    KnownReturn { signature: "getApproved(uint256)", return_types: &["address"] },
    KnownReturn { signature: "isApprovedForAll(address,address)", return_types: &["bool"] },
    KnownReturn { signature: "tokenURI(uint256)", return_types: &["string"] },
];

pub fn decode_return_data(function_signature: &str, return_data: &[u8]) -> Option<Vec<DecodedParam>> {
    if return_data.is_empty() {
        return None;
    }

    let known = KNOWN_RETURNS.iter().find(|k| k.signature == function_signature)?;

    let param_types: Vec<DynSolType> = known
        .return_types
        .iter()
        .map(|t| DynSolType::parse(t))
        .collect::<Result<Vec<_>, _>>()
        .ok()?;

    let tuple_type = DynSolType::Tuple(param_types);
    let decoded = tuple_type.abi_decode_params(return_data).ok()?;

    let values = match decoded {
        DynSolValue::Tuple(v) => v,
        _ => return None,
    };

    let params = known
        .return_types
        .iter()
        .zip(values.iter())
        .map(|(ty, val)| DecodedParam {
            type_name: ty.to_string(),
            value: format_sol_value(val),
        })
        .collect();

    Some(params)
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloy_primitives::U256;

    // 6.10
    #[test]
    fn decode_balance_of_return() {
        let data = DynSolValue::Uint(U256::from(1_000_000u64), 256).abi_encode_params();
        let result = decode_return_data("balanceOf(address)", &data);
        let params = result.expect("should decode");
        assert_eq!(params.len(), 1);
        assert_eq!(params[0].type_name, "uint256");
        assert_eq!(params[0].value, "1000000");
    }

    // 6.11
    #[test]
    fn decode_transfer_return_bool() {
        let data = DynSolValue::Bool(true).abi_encode_params();
        let result = decode_return_data("transfer(address,uint256)", &data);
        let params = result.expect("should decode");
        assert_eq!(params.len(), 1);
        assert_eq!(params[0].type_name, "bool");
        assert_eq!(params[0].value, "true");
    }

    // 6.12
    #[test]
    fn decode_unknown_function_returns_none() {
        let data = DynSolValue::Uint(U256::from(42u64), 256).abi_encode_params();
        assert!(decode_return_data("unknownFunc(uint256)", &data).is_none());
    }

    // 6.13
    #[test]
    fn decode_malformed_return_data_returns_none() {
        assert!(decode_return_data("balanceOf(address)", &[0x01]).is_none());
    }

    #[test]
    fn decode_empty_return_data_returns_none() {
        assert!(decode_return_data("transfer(address,uint256)", &[]).is_none());
    }
}
