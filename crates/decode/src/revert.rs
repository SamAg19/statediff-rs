use alloy_dyn_abi::{DynSolType, DynSolValue};

use crate::calldata::{decode_calldata_with_candidates, DecodedCall};
use std::fmt;

#[derive(Debug, Clone)]
pub enum DecodedRevert {
    ErrorString(String),
    Panic { code: u64, description: String },
    CustomError(DecodedCall),
    EmptyRevert,
    UnknownRevert {
        selector: Option<[u8; 4]>,
        data_len: usize,
    },
}

impl fmt::Display for DecodedRevert {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            DecodedRevert::ErrorString(msg) => write!(f, "Error: \"{msg}\""),
            DecodedRevert::Panic { code, description } => {
                write!(f, "Panic: {description} (code: 0x{code:02x})")
            }
            DecodedRevert::CustomError(decoded) => {
                write!(f, "{}", decoded.name)?;
                write!(f, "(")?;
                for (i, param) in decoded.params.iter().enumerate() {
                    if i > 0 {
                        write!(f, ", ")?;
                    }
                    write!(f, "{}: {}", param.type_name, param.value)?;
                }
                write!(f, ")")
            }
            DecodedRevert::EmptyRevert => write!(f, "reverted without reason"),
            DecodedRevert::UnknownRevert { selector, data_len } => match selector {
                Some(sel) => write!(
                    f,
                    "unknown revert (selector: 0x{:02x}{:02x}{:02x}{:02x}, {data_len} bytes)",
                    sel[0], sel[1], sel[2], sel[3]
                ),
                None => write!(f, "unknown revert ({data_len} bytes)"),
            },
        }
    }
}

const ERROR_STRING_SELECTOR: [u8; 4] = [0x08, 0xc3, 0x79, 0xa0];

fn try_decode_error_string(data: &[u8]) -> Option<DecodedRevert> {
    if data.len() < 4 || data[..4] != ERROR_STRING_SELECTOR {
        return None;
    }
    let string_type = DynSolType::parse("string").ok()?;
    let decoded = string_type.abi_decode_params(&data[4..]).ok()?;
    match decoded {
        DynSolValue::String(msg) => Some(DecodedRevert::ErrorString(msg)),
        _ => None,
    }
}

const PANIC_SELECTOR: [u8; 4] = [0x4e, 0x48, 0x7b, 0x71];

fn try_decode_panic(data: &[u8]) -> Option<DecodedRevert> {
    if data.len() < 4 || data[..4] != PANIC_SELECTOR {
        return None;
    }
    let uint_type = DynSolType::parse("uint256").ok()?;
    let decoded = uint_type.abi_decode_params(&data[4..]).ok()?;
    match decoded {
        DynSolValue::Uint(v, _) => {
            let code: u64 = v.try_into().ok()?;
            let description = panic_description(code).to_string();
            Some(DecodedRevert::Panic { code, description })
        }
        _ => None,
    }
}

fn try_decode_custom_error(data: &[u8], error_signatures: &[String]) -> Option<DecodedRevert> {
    if data.len() < 4 {
        return None;
    }
    let decoded = decode_calldata_with_candidates(error_signatures, data)?;
    Some(DecodedRevert::CustomError(decoded))
}

pub fn decode_revert(data: &[u8], error_signatures: Option<&[String]>) -> DecodedRevert {
    if data.is_empty() {
        return DecodedRevert::EmptyRevert;
    }
    if let Some(decoded) = try_decode_error_string(data) {
        return decoded;
    }
    if let Some(decoded) = try_decode_panic(data) {
        return decoded;
    }
    if let Some(sigs) = error_signatures {
        if data.len() >= 4 {
            if let Some(decoded) = try_decode_custom_error(data, sigs) {
                return decoded;
            }
        }
    }
    DecodedRevert::UnknownRevert {
        selector: data.get(..4).and_then(|s| s.try_into().ok()),
        data_len: data.len(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloy_primitives::U256;

    fn encode_error_string(msg: &str) -> Vec<u8> {
        let mut data = ERROR_STRING_SELECTOR.to_vec();
        data.extend_from_slice(&DynSolValue::String(msg.into()).abi_encode_params());
        data
    }

    fn encode_panic(code: u64) -> Vec<u8> {
        let mut data = PANIC_SELECTOR.to_vec();
        data.extend_from_slice(&DynSolValue::Uint(U256::from(code), 256).abi_encode_params());
        data
    }

    // 6.1
    #[test]
    fn decode_error_string_revert() {
        let data = encode_error_string("insufficient funds");
        let result = decode_revert(&data, None);
        match result {
            DecodedRevert::ErrorString(msg) => assert_eq!(msg, "insufficient funds"),
            other => panic!("expected ErrorString, got: {other}"),
        }
    }

    // 6.2
    #[test]
    fn decode_panic_assert_failure() {
        let data = encode_panic(0x01);
        let result = decode_revert(&data, None);
        match result {
            DecodedRevert::Panic { code, description } => {
                assert_eq!(code, 1);
                assert!(description.contains("assert"), "got: {description}");
            }
            other => panic!("expected Panic, got: {other}"),
        }
    }

    // 6.3
    #[test]
    fn decode_panic_overflow() {
        let data = encode_panic(0x11);
        let result = decode_revert(&data, None);
        match result {
            DecodedRevert::Panic { code, description } => {
                assert_eq!(code, 0x11);
                assert!(
                    description.contains("overflow") || description.contains("underflow"),
                    "got: {description}"
                );
            }
            other => panic!("expected Panic, got: {other}"),
        }
    }

    // 6.4
    #[test]
    fn decode_panic_division_by_zero() {
        let data = encode_panic(0x12);
        let result = decode_revert(&data, None);
        match result {
            DecodedRevert::Panic { code, description } => {
                assert_eq!(code, 0x12);
                assert!(
                    description.contains("division") || description.contains("zero"),
                    "got: {description}"
                );
            }
            other => panic!("expected Panic, got: {other}"),
        }
    }

    // 6.5
    #[test]
    fn decode_empty_revert() {
        let result = decode_revert(&[], None);
        assert!(matches!(result, DecodedRevert::EmptyRevert));
    }

    // 6.6
    #[test]
    fn decode_unknown_revert() {
        let data = [0xde, 0xad, 0xbe, 0xef, 0x01, 0x02, 0x03];
        let result = decode_revert(&data, None);
        match result {
            DecodedRevert::UnknownRevert { selector, data_len } => {
                assert_eq!(selector, Some([0xde, 0xad, 0xbe, 0xef]));
                assert_eq!(data_len, 7);
            }
            other => panic!("expected UnknownRevert, got: {other}"),
        }
    }

    // 6.7
    #[test]
    fn decode_short_revert_data() {
        let data = [0xab, 0xcd];
        let result = decode_revert(&data, None);
        match result {
            DecodedRevert::UnknownRevert { selector, data_len } => {
                assert_eq!(selector, None);
                assert_eq!(data_len, 2);
            }
            other => panic!("expected UnknownRevert, got: {other}"),
        }
    }

    // 6.8
    #[test]
    fn decode_custom_error_with_candidates() {
        let sig = "InsufficientBalance(uint256,uint256)";
        let hash = alloy_primitives::keccak256(sig.as_bytes());
        let mut data = hash[..4].to_vec();
        data.extend_from_slice(
            &DynSolValue::Tuple(vec![
                DynSolValue::Uint(U256::from(100u64), 256),
                DynSolValue::Uint(U256::from(200u64), 256),
            ])
            .abi_encode_params(),
        );
        let candidates = vec![sig.to_string()];
        let result = decode_revert(&data, Some(&candidates));
        match result {
            DecodedRevert::CustomError(decoded) => {
                assert_eq!(decoded.name, "InsufficientBalance");
                assert_eq!(decoded.params.len(), 2);
                assert_eq!(decoded.params[0].value, "100");
                assert_eq!(decoded.params[1].value, "200");
            }
            other => panic!("expected CustomError, got: {other}"),
        }
    }

    // 6.9
    #[test]
    fn decode_error_string_with_malformed_abi_data() {
        let mut data = ERROR_STRING_SELECTOR.to_vec();
        data.extend_from_slice(&[0xff, 0xfe, 0x01]);
        let result = decode_revert(&data, None);
        assert!(
            matches!(result, DecodedRevert::UnknownRevert { .. }),
            "expected UnknownRevert for malformed data, got: {result}"
        );
    }

    // 6.14
    #[test]
    fn display_error_string() {
        let d = DecodedRevert::ErrorString("bad input".into());
        assert_eq!(d.to_string(), "Error: \"bad input\"");
    }

    #[test]
    fn display_panic() {
        let d = DecodedRevert::Panic {
            code: 0x11,
            description: "arithmetic overflow/underflow".into(),
        };
        assert_eq!(d.to_string(), "Panic: arithmetic overflow/underflow (code: 0x11)");
    }

    #[test]
    fn display_empty_revert() {
        let d = DecodedRevert::EmptyRevert;
        assert_eq!(d.to_string(), "reverted without reason");
    }

    #[test]
    fn display_unknown_revert_with_selector() {
        let d = DecodedRevert::UnknownRevert {
            selector: Some([0xde, 0xad, 0xbe, 0xef]),
            data_len: 36,
        };
        let s = d.to_string();
        assert!(s.contains("deadbeef"), "got: {s}");
        assert!(s.contains("36 bytes"), "got: {s}");
    }

    #[test]
    fn display_unknown_revert_no_selector() {
        let d = DecodedRevert::UnknownRevert {
            selector: None,
            data_len: 2,
        };
        let s = d.to_string();
        assert!(!s.contains("selector"), "got: {s}");
        assert!(s.contains("2 bytes"), "got: {s}");
    }

    // 6.15
    #[test]
    fn panic_description_known_codes() {
        assert!(panic_description(0x01).contains("assert"));
        assert!(panic_description(0x11).contains("overflow"));
        assert!(panic_description(0x12).contains("division"));
        assert!(panic_description(0x31).contains("pop"));
        assert!(panic_description(0x32).contains("index"));
        assert!(panic_description(0x41).contains("memory"));
    }

    #[test]
    fn panic_description_unknown_code() {
        assert!(panic_description(0xFF).contains("unknown"));
    }
}

pub fn panic_description(code: u64) -> &'static str {
    match code {
        0x00 => "generic/compiler-inserted panic",
        0x01 => "assert() failure",
        0x11 => "arithmetic overflow/underflow",
        0x12 => "division or modulo by zero",
        0x21 => "conversion to negative enum value",
        0x22 => "access to incorrectly encoded storage byte array",
        0x31 => ".pop() on empty array",
        0x32 => "array/bytes index out of bounds",
        0x41 => "too much memory allocated",
        0x51 => "internal function pointer called with wrong type",
        _ => "unknown panic code",
    }
}
