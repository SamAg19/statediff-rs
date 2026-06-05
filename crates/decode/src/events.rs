use alloy_dyn_abi::DynSolType;
use alloy_primitives::B256;

use crate::calldata::{bytes_to_hex, format_sol_value, parse_signature};

pub fn decode_event(signature: &str, topics: &[B256], data: &[u8]) -> Option<DecodedEvent> {
    let (name, param_types) = parse_signature(signature)?;

    if topics.is_empty() {
        return None;
    }

    let indexed_topic_count = topics.len() - 1;
    let indexed_flags = infer_indexed(&param_types, indexed_topic_count)?;

    let mut indexed_topic_idx = 1;
    let non_indexed_types: Vec<&String> = param_types
        .iter()
        .zip(indexed_flags.iter())
        .filter(|&(_, &indexed)| !indexed)
        .map(|(t, _)| t)
        .collect();

    let non_indexed_values = if non_indexed_types.is_empty() {
        vec![]
    } else {
        let sol_types: Vec<DynSolType> = non_indexed_types
            .iter()
            .map(|t| DynSolType::parse(t))
            .collect::<Result<_, _>>()
            .ok()?;
        let tuple_type = DynSolType::Tuple(sol_types);
        let decoded = tuple_type.abi_decode_params(data).ok()?;
        match decoded {
            alloy_dyn_abi::DynSolValue::Tuple(values) => values,
            single => vec![single],
        }
    };

    let mut non_indexed_idx = 0;
    let mut params = Vec::with_capacity(param_types.len());

    for (i, type_name) in param_types.iter().enumerate() {
        if indexed_flags[i] {
            let topic = &topics[indexed_topic_idx];
            indexed_topic_idx += 1;

            if is_dynamic_type(type_name) {
                params.push(DecodedEventParam {
                    type_name: type_name.clone(),
                    value: bytes_to_hex(topic.as_ref()),
                    indexed: true,
                    hashed: true,
                });
            } else {
                let sol_type = DynSolType::parse(type_name).ok()?;
                let decoded_value = sol_type.abi_decode(topic.as_ref()).ok()?;
                params.push(DecodedEventParam {
                    type_name: type_name.clone(),
                    value: format_sol_value(&decoded_value),
                    indexed: true,
                    hashed: false,
                });
            }
        } else {
            let value = non_indexed_values.get(non_indexed_idx)?;
            non_indexed_idx += 1;
            params.push(DecodedEventParam {
                type_name: type_name.clone(),
                value: format_sol_value(value),
                indexed: false,
                hashed: false,
            });
        }
    }

    Some(DecodedEvent {
        name,
        full_signature: signature.to_string(),
        params,
    })
}

pub fn is_dynamic_type(type_str: &str) -> bool {
    DynSolType::parse(type_str)
        .map(|t| t.is_dynamic())
        .unwrap_or(false)
}

pub fn infer_indexed(param_types: &[String], topic_count: usize) -> Option<Vec<bool>> {
    if topic_count > param_types.len() {
        return None;
    }
    Some(
        (0..param_types.len())
            .map(|i| i < topic_count)
            .collect(),
    )
}

#[derive(Debug, Clone)]
pub struct DecodedEvent {
    pub name: String,
    pub full_signature: String,
    pub params: Vec<DecodedEventParam>,
}

#[derive(Debug, Clone)]
pub struct DecodedEventParam {
    pub type_name: String,
    pub value: String,
    pub indexed: bool,
    pub hashed: bool,
}

#[cfg(test)]
mod tests {
    use alloy_primitives::{Address, U256, keccak256};

    use super::*;

    fn s(v: &str) -> String {
        v.to_string()
    }

    // Test 9.1: ERC-20 Transfer
    #[test]
    fn decode_erc20_transfer() {
        let sig = "Transfer(address,address,uint256)";
        let topic0 = keccak256(sig);
        let sender = Address::repeat_byte(0x11);
        let recipient = Address::repeat_byte(0x22);

        let mut topic1 = [0u8; 32];
        topic1[12..].copy_from_slice(sender.as_ref());
        let mut topic2 = [0u8; 32];
        topic2[12..].copy_from_slice(recipient.as_ref());

        let amount = U256::from(1_000_000u64);
        let data = amount.to_be_bytes::<32>();

        let topics = vec![topic0, B256::from(topic1), B256::from(topic2)];
        let decoded = decode_event(sig, &topics, &data).expect("should decode");

        assert_eq!(decoded.name, "Transfer");
        assert_eq!(decoded.params.len(), 3);
        assert!(decoded.params[0].indexed);
        assert_eq!(decoded.params[0].type_name, "address");
        assert!(decoded.params[1].indexed);
        assert_eq!(decoded.params[1].type_name, "address");
        assert!(!decoded.params[2].indexed);
        assert_eq!(decoded.params[2].type_name, "uint256");
        assert_eq!(decoded.params[2].value, "1000000");
        assert!(!decoded.params[0].hashed);
        assert!(!decoded.params[1].hashed);
        assert!(!decoded.params[2].hashed);
    }

    // Test 9.2: indexed dynamic type shows as hashed
    #[test]
    fn decode_indexed_dynamic_type_is_hashed() {
        let sig = "Message(string,uint256)";
        let topic0 = keccak256(sig);
        let string_hash = keccak256("hello world");

        let amount = U256::from(42u64);
        let data = amount.to_be_bytes::<32>();

        let topics = vec![topic0, string_hash];
        let decoded = decode_event(sig, &topics, &data).expect("should decode");

        assert_eq!(decoded.params.len(), 2);
        assert!(decoded.params[0].indexed);
        assert!(decoded.params[0].hashed);
        assert_eq!(decoded.params[0].type_name, "string");
        assert!(!decoded.params[1].indexed);
        assert!(!decoded.params[1].hashed);
    }

    // Test 9.5: more topics than parameters
    #[test]
    fn decode_more_topics_than_params_returns_none() {
        let sig = "Deposit(uint256)";
        let topic0 = keccak256(sig);
        let topics = vec![topic0, B256::ZERO, B256::ZERO];
        let result = decode_event(sig, &topics, &[]);
        assert!(result.is_none());
    }

    // Test 9.6: infer_indexed
    #[test]
    fn infer_indexed_two_of_three() {
        let types = vec![s("address"), s("address"), s("uint256")];
        assert_eq!(infer_indexed(&types, 2), Some(vec![true, true, false]));
    }

    #[test]
    fn infer_indexed_zero_topics() {
        let types = vec![s("uint256")];
        assert_eq!(infer_indexed(&types, 0), Some(vec![false]));
    }

    #[test]
    fn infer_indexed_empty_params() {
        let types: Vec<String> = vec![];
        assert_eq!(infer_indexed(&types, 0), Some(vec![]));
    }

    #[test]
    fn infer_indexed_too_many_topics() {
        let types = vec![s("uint256")];
        assert_eq!(infer_indexed(&types, 2), None);
    }

    // Test 9.7: is_dynamic_type
    #[test]
    fn dynamic_types_detected() {
        assert!(is_dynamic_type("string"));
        assert!(is_dynamic_type("bytes"));
        assert!(is_dynamic_type("uint256[]"));
        assert!(is_dynamic_type("string[2]"));
    }

    #[test]
    fn static_types_detected() {
        assert!(!is_dynamic_type("address"));
        assert!(!is_dynamic_type("bytes32"));
        assert!(!is_dynamic_type("uint256"));
        assert!(!is_dynamic_type("bool"));
    }
}
