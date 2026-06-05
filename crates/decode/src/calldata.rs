use alloy_dyn_abi::{DynSolType, DynSolValue};

#[derive(Debug, Clone)]
pub struct DecodedCall {
    pub name: String,
    pub full_signature: String,
    pub params: Vec<DecodedParam>,
    pub selector: [u8; 4],
    pub alternatives: Vec<String>,
}

#[derive(Debug, Clone)]
pub struct DecodedParam {
    pub type_name: String,
    pub value: String,
}

pub(crate) fn bytes_to_hex(bytes: &[u8]) -> String {
    let mut s = String::with_capacity(2 + bytes.len() * 2);
    s.push_str("0x");
    for b in bytes {
        s.push_str(&format!("{b:02x}"));
    }
    s
}

pub fn format_sol_value(value: &DynSolValue) -> String {
    match value {
        DynSolValue::Address(addr) => addr.to_checksum(None),
        DynSolValue::Uint(v, _) => v.to_string(),
        DynSolValue::Int(v, _) => v.to_string(),
        DynSolValue::Bool(b) => if *b { "true" } else { "false" }.to_string(),
        DynSolValue::FixedBytes(word, size) => bytes_to_hex(&word[..*size]),
        DynSolValue::Bytes(bytes) => {
            if bytes.len() > 32 {
                format!("{}...", bytes_to_hex(&bytes[..32]))
            } else {
                bytes_to_hex(bytes)
            }
        }
        DynSolValue::String(s) => {
            if s.len() > 64 {
                format!("\"{}...\"", &s[..64])
            } else {
                format!("\"{s}\"")
            }
        }
        DynSolValue::Array(values) | DynSolValue::FixedArray(values) => {
            if values.len() > 5 {
                let items: Vec<String> = values[..5].iter().map(format_sol_value).collect();
                format!("[{}, ...{} more]", items.join(", "), values.len() - 5)
            } else {
                let items: Vec<String> = values.iter().map(format_sol_value).collect();
                format!("[{}]", items.join(", "))
            }
        }
        DynSolValue::Tuple(values) => {
            let items: Vec<String> = values.iter().map(format_sol_value).collect();
            format!("({})", items.join(", "))
        }
        DynSolValue::Function(f) => bytes_to_hex(f.as_ref()),
        #[allow(unreachable_patterns)]
        other => format!("{other:?}"),
    }
}

pub fn decode_calldata(signature: &str, calldata: &[u8]) -> Option<DecodedCall> {
    if calldata.len() < 4 {
        return None;
    }

    let selector: [u8; 4] = calldata[..4].try_into().ok()?;
    let params_data = &calldata[4..];

    let (name, type_strings) = parse_signature(signature)?;

    let param_types: Vec<DynSolType> = type_strings
        .iter()
        .map(|t| DynSolType::parse(t))
        .collect::<Result<Vec<_>, _>>()
        .ok()?;

    let tuple_type = DynSolType::Tuple(param_types);
    let decoded = tuple_type.abi_decode_params(params_data).ok()?;

    let values = match decoded {
        DynSolValue::Tuple(v) => v,
        _ => return None,
    };

    let params = type_strings
        .iter()
        .zip(values.iter())
        .map(|(ty, val)| DecodedParam {
            type_name: ty.clone(),
            value: format_sol_value(val),
        })
        .collect();

    Some(DecodedCall {
        name,
        full_signature: signature.to_string(),
        params,
        selector,
        alternatives: vec![],
    })
}

pub fn decode_calldata_with_candidates(
    candidates: &[String],
    calldata: &[u8],
) -> Option<DecodedCall> {
    for (i, candidate) in candidates.iter().enumerate() {
        if let Some(mut decoded) = decode_calldata(candidate, calldata) {
            decoded.alternatives = candidates
                .iter()
                .enumerate()
                .filter(|(j, _)| *j != i)
                .map(|(_, s)| s.clone())
                .collect();
            return Some(decoded);
        }
    }
    None
}

pub fn parse_signature(sig: &str) -> Option<(String, Vec<String>)> {
    let open = sig.find('(')?;
    let close = sig.rfind(')')?;

    if close < open {
        return None;
    }

    let after_close = &sig[close + 1..];
    if !after_close.trim().is_empty() {
        return None;
    }

    let name = sig[..open].trim();
    if name.is_empty() {
        return None;
    }
    let name = name.to_string();

    let inner = &sig[open + 1..close];
    if inner.is_empty() {
        return Some((name, vec![]));
    }

    let mut params = Vec::new();
    let mut depth = 0i32;
    let mut start = 0;

    for (i, ch) in inner.char_indices() {
        match ch {
            '(' => depth += 1,
            ')' => {
                depth -= 1;
                if depth < 0 {
                    return None;
                }
            }
            ',' if depth == 0 => {
                let param = inner[start..i].trim();
                if param.is_empty() {
                    return None;
                }
                params.push(param.to_string());
                start = i + 1;
            }
            _ => {}
        }
    }

    if depth != 0 {
        return None;
    }

    let last = inner[start..].trim();
    if last.is_empty() {
        return None;
    }
    params.push(last.to_string());

    Some((name, params))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_signature_basic() {
        let (name, params) = parse_signature("transfer(address,uint256)").unwrap();
        assert_eq!(name, "transfer");
        assert_eq!(params, vec!["address", "uint256"]);
    }

    #[test]
    fn parse_signature_no_params() {
        let (name, params) = parse_signature("receive()").unwrap();
        assert_eq!(name, "receive");
        assert!(params.is_empty());
    }

    #[test]
    fn parse_signature_single_param() {
        let (name, params) = parse_signature("balanceOf(address)").unwrap();
        assert_eq!(name, "balanceOf");
        assert_eq!(params, vec!["address"]);
    }

    #[test]
    fn parse_signature_nested_tuple() {
        let (name, params) = parse_signature("multicall((address,bytes)[])").unwrap();
        assert_eq!(name, "multicall");
        assert_eq!(params, vec!["(address,bytes)[]"]);
    }

    #[test]
    fn parse_signature_deeply_nested_tuple() {
        let (name, params) =
            parse_signature("foo((address,(uint256,bytes32))[],bool)").unwrap();
        assert_eq!(name, "foo");
        assert_eq!(params, vec!["(address,(uint256,bytes32))[]", "bool"]);
    }

    #[test]
    fn parse_signature_array_types() {
        let (name, params) = parse_signature("batchTransfer(address[],uint256[])").unwrap();
        assert_eq!(name, "batchTransfer");
        assert_eq!(params, vec!["address[]", "uint256[]"]);
    }

    #[test]
    fn parse_signature_trims_name() {
        let (name, params) = parse_signature("  transfer(address)").unwrap();
        assert_eq!(name, "transfer");
        assert_eq!(params, vec!["address"]);
    }

    #[test]
    fn parse_signature_rejects_empty_string() {
        assert!(parse_signature("").is_none());
    }

    #[test]
    fn parse_signature_rejects_no_parens() {
        assert!(parse_signature("noparens").is_none());
    }

    #[test]
    fn parse_signature_rejects_unbalanced_open() {
        assert!(parse_signature("bad(").is_none());
    }

    #[test]
    fn parse_signature_rejects_trailing_content() {
        assert!(parse_signature("transfer(address)junk").is_none());
    }

    #[test]
    fn parse_signature_rejects_extra_closing_paren() {
        assert!(parse_signature("foo(uint256))").is_none());
    }

    #[test]
    fn parse_signature_rejects_double_comma() {
        assert!(parse_signature("foo(address,,uint256)").is_none());
    }

    #[test]
    fn parse_signature_rejects_leading_comma() {
        assert!(parse_signature("foo(,address)").is_none());
    }

    #[test]
    fn parse_signature_rejects_trailing_comma() {
        assert!(parse_signature("foo(address,)").is_none());
    }

    #[test]
    fn parse_signature_rejects_empty_name() {
        assert!(parse_signature("(uint256)").is_none());
    }

    #[test]
    fn parse_signature_rejects_whitespace_only_name() {
        assert!(parse_signature("   (uint256)").is_none());
    }

    fn build_transfer_calldata(to: alloy_primitives::Address, amount: alloy_primitives::U256) -> Vec<u8> {
        let selector: [u8; 4] = [0xa9, 0x05, 0x9c, 0xbb];
        let mut calldata = selector.to_vec();
        // ABI-encode address: left-padded to 32 bytes
        let mut addr_word = [0u8; 32];
        addr_word[12..].copy_from_slice(to.as_ref());
        calldata.extend_from_slice(&addr_word);
        // ABI-encode uint256
        let amount_bytes: [u8; 32] = amount.to_be_bytes();
        calldata.extend_from_slice(&amount_bytes);
        calldata
    }

    #[test]
    fn decode_calldata_erc20_transfer() {
        let to = alloy_primitives::address!("0xd8dA6BF26964aF9D7eEd9e03E53415D37aA96045");
        let amount = alloy_primitives::U256::from(1_000_000u64);
        let calldata = build_transfer_calldata(to, amount);

        let decoded = decode_calldata("transfer(address,uint256)", &calldata).unwrap();
        assert_eq!(decoded.name, "transfer");
        assert_eq!(decoded.full_signature, "transfer(address,uint256)");
        assert_eq!(decoded.selector, [0xa9, 0x05, 0x9c, 0xbb]);
        assert_eq!(decoded.params.len(), 2);
        assert_eq!(decoded.params[0].type_name, "address");
        assert!(decoded.params[0].value.contains("d8dA6BF26964aF9D7eEd9e03E53415D37aA96045"));
        assert_eq!(decoded.params[1].type_name, "uint256");
        assert_eq!(decoded.params[1].value, "1000000");
        assert!(decoded.alternatives.is_empty());
    }

    #[test]
    fn decode_calldata_short_data() {
        assert!(decode_calldata("transfer(address,uint256)", &[0xaa, 0xbb]).is_none());
    }

    #[test]
    fn decode_calldata_empty() {
        assert!(decode_calldata("transfer(address,uint256)", &[]).is_none());
    }

    #[test]
    fn decode_calldata_malformed_abi_data() {
        // Valid selector but truncated param data
        let calldata = [0xa9, 0x05, 0x9c, 0xbb, 0x00, 0x01];
        assert!(decode_calldata("transfer(address,uint256)", &calldata).is_none());
    }

    #[test]
    fn decode_calldata_mismatched_param_count() {
        let to = alloy_primitives::address!("0xd8dA6BF26964aF9D7eEd9e03E53415D37aA96045");
        let amount = alloy_primitives::U256::from(1_000_000u64);
        let calldata = build_transfer_calldata(to, amount);
        // Try decoding with a 3-param signature against 2-param calldata
        assert!(decode_calldata("foo(address,uint256,bool)", &calldata).is_none());
    }

    #[test]
    fn decode_calldata_with_candidates_picks_first_match() {
        let to = alloy_primitives::address!("0xd8dA6BF26964aF9D7eEd9e03E53415D37aA96045");
        let amount = alloy_primitives::U256::from(500u64);
        let calldata = build_transfer_calldata(to, amount);

        let candidates = vec![
            "wrongFunc(address,uint256,bool)".to_string(), // wrong param count, fails
            "transfer(address,uint256)".to_string(),       // correct, succeeds
            "otherFunc(address,uint256)".to_string(),      // not tried
        ];

        let decoded = decode_calldata_with_candidates(&candidates, &calldata).unwrap();
        assert_eq!(decoded.name, "transfer");
        assert_eq!(decoded.alternatives.len(), 2);
        assert!(decoded.alternatives.contains(&"wrongFunc(address,uint256,bool)".to_string()));
        assert!(decoded.alternatives.contains(&"otherFunc(address,uint256)".to_string()));
    }

    #[test]
    fn decode_calldata_with_candidates_returns_none_when_all_fail() {
        let calldata = [0xaa, 0xbb, 0xcc, 0xdd, 0x00];
        let candidates = vec![
            "foo(address,uint256)".to_string(),
            "bar(bool)".to_string(),
        ];
        assert!(decode_calldata_with_candidates(&candidates, &calldata).is_none());
    }

    #[test]
    fn format_sol_value_address() {
        let addr = alloy_primitives::address!("0xd8dA6BF26964aF9D7eEd9e03E53415D37aA96045");
        let val = DynSolValue::Address(addr);
        let formatted = format_sol_value(&val);
        assert!(formatted.contains("0xd8dA6BF26964aF9D7eEd9e03E53415D37aA96045"));
    }

    #[test]
    fn format_sol_value_uint() {
        let val = DynSolValue::Uint(alloy_primitives::U256::from(42u64), 256);
        assert_eq!(format_sol_value(&val), "42");
    }

    #[test]
    fn format_sol_value_bool() {
        assert_eq!(format_sol_value(&DynSolValue::Bool(true)), "true");
        assert_eq!(format_sol_value(&DynSolValue::Bool(false)), "false");
    }

    #[test]
    fn format_sol_value_string() {
        let val = DynSolValue::String("hello".to_string());
        assert_eq!(format_sol_value(&val), "\"hello\"");
    }

    #[test]
    fn format_sol_value_string_truncation() {
        let long = "a".repeat(100);
        let val = DynSolValue::String(long);
        let formatted = format_sol_value(&val);
        assert!(formatted.ends_with("...\""));
        assert!(formatted.len() < 100);
    }

    #[test]
    fn format_sol_value_bytes_truncation() {
        let val = DynSolValue::Bytes(vec![0xab; 64]);
        let formatted = format_sol_value(&val);
        assert!(formatted.starts_with("0x"));
        assert!(formatted.ends_with("..."));
    }

    #[test]
    fn format_sol_value_array_truncation() {
        let items: Vec<DynSolValue> = (0..10)
            .map(|i| DynSolValue::Uint(alloy_primitives::U256::from(i), 256))
            .collect();
        let val = DynSolValue::Array(items);
        let formatted = format_sol_value(&val);
        assert!(formatted.contains("...5 more"));
    }

    #[test]
    fn format_sol_value_tuple() {
        let val = DynSolValue::Tuple(vec![
            DynSolValue::Bool(true),
            DynSolValue::Uint(alloy_primitives::U256::from(7u64), 256),
        ]);
        assert_eq!(format_sol_value(&val), "(true, 7)");
    }
}
