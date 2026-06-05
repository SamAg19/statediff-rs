use std::collections::HashMap;

use alloy_primitives::{Address, B256};
use decode::calldata::decode_calldata_with_candidates;
use decode::returns::decode_return_data;
use decode::revert::decode_revert;
use evm::result::{CallFrame, ExecutionStatus};
use owo_colors::OwoColorize;

use crate::events::format_event;

pub fn format_trace(
    root: &CallFrame,
    signatures: &HashMap<[u8; 4], Vec<String>>,
    error_signatures: &HashMap<[u8; 4], Vec<String>>,
    event_signatures: &HashMap<B256, Vec<String>>,
    color: bool,
) -> String {
    let mut buf = String::new();
    format_frame(root, "", true, true, signatures, error_signatures, event_signatures, color, &mut buf);
    buf
}

fn format_frame(
    frame: &CallFrame,
    prefix: &str,
    is_root: bool,
    is_last: bool,
    signatures: &HashMap<[u8; 4], Vec<String>>,
    error_signatures: &HashMap<[u8; 4], Vec<String>>,
    event_signatures: &HashMap<B256, Vec<String>>,
    color: bool,
    buf: &mut String,
) {
    let addr = frame_address(frame, is_root);
    let connector = if is_root {
        ""
    } else if is_last {
        "└─ "
    } else {
        "├─ "
    };

    let status_marker = match frame.success {
        ExecutionStatus::Success => colorize("✓", |s| s.green().to_string(), color),
        ExecutionStatus::Revert => colorize("✗", |s| s.red().to_string(), color),
        ExecutionStatus::Halt => colorize("‼", |s| s.red().to_string(), color),
    };

    let kind_str = frame.kind.to_string();
    let kind_display = colorize(&kind_str, |s| s.cyan().to_string(), color);

    let decoded_call = if !frame.is_create() {
        frame.selector().and_then(|sel| {
            signatures
                .get(&sel)
                .and_then(|candidates| decode_calldata_with_candidates(candidates, &frame.calldata))
        })
    } else {
        None
    };

    let selector_display = if frame.is_create() {
        if let Some(created) = frame.created_address {
            format!(" → {}", short_address(&created))
        } else {
            " [deploy]".to_string()
        }
    } else if let Some(ref decoded) = decoded_call {
        let name = colorize(&decoded.name, |s| s.cyan().to_string(), color);
        let params_str: Vec<String> = decoded
            .params
            .iter()
            .map(|p| {
                let ty = colorize(&p.type_name, |s| s.dimmed().to_string(), color);
                format!("{ty}: {}", p.value)
            })
            .collect();
        format!(" {name}({params_str})", params_str = params_str.join(", "))
    } else if let Some(sel) = frame.selector() {
        format_raw_selector(&sel, &frame.calldata)
    } else if !frame.calldata.is_empty() {
        let hex: String = frame.calldata.iter().map(|b| format!("{b:02x}")).collect();
        format!(" 0x{hex}")
    } else {
        String::new()
    };

    let return_display = if frame.success == ExecutionStatus::Success {
        if let Some(ref decoded) = decoded_call {
            if !frame.return_data.is_empty() {
                if let Some(params) = decode_return_data(&decoded.full_signature, &frame.return_data) {
                    let formatted: Vec<String> = params.iter().map(|p| p.value.clone()).collect();
                    let arrow = colorize("→", |s| s.green().to_string(), color);
                    if formatted.len() == 1 {
                        format!(" {arrow} {}", formatted[0])
                    } else {
                        format!(" {arrow} ({})", formatted.join(", "))
                    }
                } else {
                    String::new()
                }
            } else {
                String::new()
            }
        } else {
            String::new()
        }
    } else {
        String::new()
    };

    let value_display = if frame.value != alloy_primitives::U256::ZERO {
        format!(" [value: {} wei]", frame.value)
    } else {
        String::new()
    };

    let gas_display = format!("({} / {})", frame.gas_used, frame.gas_limit);

    let revert_info = if frame.success == ExecutionStatus::Revert {
        match &frame.revert_data {
            Some(data) if !data.is_empty() => {
                let revert_sel: Option<[u8; 4]> = data.get(..4).and_then(|s| s.try_into().ok());
                let err_candidates = revert_sel.and_then(|s| error_signatures.get(&s));
                let decoded = decode_revert(data, err_candidates.map(|v| v.as_slice()));
                match &decoded {
                    decode::revert::DecodedRevert::UnknownRevert { .. } => {
                        format!(" ({} bytes)", data.len())
                    }
                    _ => format!(" {decoded}"),
                }
            }
            _ => String::new(),
        }
    } else {
        String::new()
    };

    buf.push_str(&format!(
        "{prefix}{connector}[{status_marker}] {kind_display} {addr}{selector_display}{revert_info}{value_display} {gas_display}{return_display}\n"
    ));

    let event_prefix = if is_root {
        "     ".to_string()
    } else if is_last {
        format!("{prefix}      ")
    } else {
        format!("{prefix}│     ")
    };
    for log in &frame.logs {
        let formatted = format_event(log, event_signatures, color);
        buf.push_str(&format!("{event_prefix}{formatted}\n"));
    }

    for sw in &frame.storage_writes {
        let slot_hex = format!("{}", sw.slot);
        let slot_short = if slot_hex.len() > 18 {
            format!("{}…{}", &slot_hex[..10], &slot_hex[slot_hex.len()-4..])
        } else {
            slot_hex
        };
        let addr_short = short_address(&sw.address);
        let value_display = if sw.after == alloy_primitives::U256::ZERO {
            "0".to_string()
        } else if sw.after < alloy_primitives::U256::from(1_000_000u64) {
            format!("{}", sw.after)
        } else {
            let hex = format!("{:#x}", sw.after);
            if hex.len() > 18 {
                format!("{}…{}", &hex[..10], &hex[hex.len()-4..])
            } else {
                hex
            }
        };
        let label = colorize("sstore", |s| s.yellow().to_string(), color);
        buf.push_str(&format!("{event_prefix}{label} {addr_short}[{slot_short}] ← {value_display}\n"));
    }

    let child_count = frame.children.len();
    for (i, child) in frame.children.iter().enumerate() {
        let is_last_child = i == child_count - 1;
        let child_prefix = if is_root {
            String::new()
        } else {
            let continuation = if is_last { "   " } else { "│  " };
            format!("{prefix}{continuation}")
        };
        format_frame(child, &child_prefix, false, is_last_child, signatures, error_signatures, event_signatures, color, buf);
    }
}

fn format_raw_selector(sel: &[u8; 4], calldata: &[u8]) -> String {
    let selector_hex = format!("0x{:02x}{:02x}{:02x}{:02x}", sel[0], sel[1], sel[2], sel[3]);
    let params = &calldata[4..];
    if params.is_empty() {
        format!(" {selector_hex}")
    } else {
        let params_hex: String = params.iter().map(|b| format!("{b:02x}")).collect();
        format!(" {selector_hex} (0x{params_hex})")
    }
}

fn frame_address(frame: &CallFrame, is_root: bool) -> String {
    if frame.is_create() {
        if let Some(addr) = frame.created_address {
            return short_address(&addr);
        }
        return "???".to_string();
    }
    match is_root {
        true => frame.target.or(frame.code_address),
        false => frame.code_address.or(frame.target),
    }
    .map(|addr| short_address(&addr))
    .unwrap_or_else(|| "???".to_string())
}

fn short_address(addr: &Address) -> String {
    addr.to_checksum(None)
}

fn colorize(text: &str, color_fn: impl Fn(&str) -> String, enabled: bool) -> String {
    if enabled {
        color_fn(text)
    } else {
        text.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloy_primitives::{Bytes, U256, address};
    use evm::result::CallKind;

    fn empty_sigs() -> HashMap<[u8; 4], Vec<String>> {
        HashMap::new()
    }

    fn make_frame(
        kind: CallKind,
        code_address: Option<Address>,
        calldata: &[u8],
        success: ExecutionStatus,
        children: Vec<CallFrame>,
    ) -> CallFrame {
        CallFrame {
            depth: 0,
            kind,
            caller: Address::ZERO,
            target: code_address,
            code_address,
            created_address: None,
            value: U256::ZERO,
            calldata: Bytes::copy_from_slice(calldata),
            return_data: Bytes::new(),
            revert_data: None,
            gas_limit: 100_000,
            gas_used: 21_000,
            success,
            children,
            logs: vec![],
            storage_writes: vec![],
        }
    }

    #[test]
    fn single_frame_no_tree_characters() {
        let addr = address!("d8dA6BF26964aF9D7eEd9e03E53415D37aA96045");
        let frame = make_frame(CallKind::Call, Some(addr), &[0xde, 0xad, 0xbe, 0xef], ExecutionStatus::Success, vec![]);
        let output = format_trace(&frame, &empty_sigs(), &empty_sigs(), &HashMap::new(), false);
        assert!(output.contains("CALL"));
        assert!(output.contains("✓"));
        assert!(output.contains("21000"));
        assert!(!output.contains("├─"));
        assert!(!output.contains("└─"));
        assert!(!output.contains("│"));
        assert_eq!(output.lines().count(), 1);
    }

    #[test]
    fn nested_trace_tree_characters() {
        let addr = address!("d8dA6BF26964aF9D7eEd9e03E53415D37aA96045");
        let grandchild = make_frame(CallKind::Call, Some(addr), &[0x11, 0x22, 0x33, 0x44], ExecutionStatus::Success, vec![]);
        let child_a = make_frame(CallKind::Call, Some(addr), &[0xaa, 0xbb, 0xcc, 0xdd], ExecutionStatus::Success, vec![grandchild]);
        let child_b = make_frame(CallKind::StaticCall, Some(addr), &[0xee, 0xff, 0x00, 0x11], ExecutionStatus::Success, vec![]);
        let root = make_frame(CallKind::Call, Some(addr), &[0xde, 0xad, 0xbe, 0xef], ExecutionStatus::Success, vec![child_a, child_b]);

        let output = format_trace(&root, &empty_sigs(), &empty_sigs(), &HashMap::new(), false);
        let lines: Vec<&str> = output.lines().collect();
        assert_eq!(lines.len(), 4);
        assert!(lines[1].contains("├─"));
        assert!(lines[2].contains("└─"));
        assert!(lines[2].contains("│"));
        assert!(lines[3].contains("└─"));
    }

    #[test]
    fn reverted_frame_shows_marker_and_bytes() {
        let addr = address!("d8dA6BF26964aF9D7eEd9e03E53415D37aA96045");
        let mut child = make_frame(CallKind::Call, Some(addr), &[0xaa, 0xbb, 0xcc, 0xdd], ExecutionStatus::Revert, vec![]);
        child.revert_data = Some(Bytes::copy_from_slice(&[0x08, 0xc3, 0x79, 0xa0, 0x00]));
        let root = make_frame(CallKind::Call, Some(addr), &[0xde, 0xad, 0xbe, 0xef], ExecutionStatus::Success, vec![child]);

        let output = format_trace(&root, &empty_sigs(), &empty_sigs(), &HashMap::new(), false);
        assert!(output.contains("✗"));
        assert!(output.contains("5 bytes"));
    }

    #[test]
    fn create_frame_shows_deploy_marker() {
        let created = address!("1234567890abcdef1234567890abcdef12345678");
        let mut frame = make_frame(CallKind::Create, None, &[0x60, 0x80, 0x60, 0x40], ExecutionStatus::Success, vec![]);
        frame.created_address = Some(created);

        let output = format_trace(&frame, &empty_sigs(), &empty_sigs(), &HashMap::new(), false);
        assert!(output.contains("CREATE"));
        assert!(output.contains("→"));
    }

    #[test]
    fn color_disabled_no_ansi_codes() {
        let addr = address!("d8dA6BF26964aF9D7eEd9e03E53415D37aA96045");
        let frame = make_frame(CallKind::Call, Some(addr), &[0xde, 0xad, 0xbe, 0xef], ExecutionStatus::Success, vec![]);
        let output = format_trace(&frame, &empty_sigs(), &empty_sigs(), &HashMap::new(), false);
        assert!(!output.contains("\x1b["));
    }

    fn build_transfer_calldata(to: Address, amount: U256) -> Vec<u8> {
        let selector: [u8; 4] = [0xa9, 0x05, 0x9c, 0xbb];
        let mut calldata = selector.to_vec();
        let mut addr_word = [0u8; 32];
        addr_word[12..].copy_from_slice(to.as_ref());
        calldata.extend_from_slice(&addr_word);
        let amount_bytes: [u8; 32] = amount.to_be_bytes();
        calldata.extend_from_slice(&amount_bytes);
        calldata
    }

    #[test]
    fn format_trace_with_decoded_signatures() {
        let addr = address!("d8dA6BF26964aF9D7eEd9e03E53415D37aA96045");
        let to = address!("1234567890abcdef1234567890abcdef12345678");
        let calldata = build_transfer_calldata(to, U256::from(1_000_000u64));

        let frame = make_frame(CallKind::Call, Some(addr), &calldata, ExecutionStatus::Success, vec![]);

        let mut sigs = HashMap::new();
        sigs.insert([0xa9, 0x05, 0x9c, 0xbb], vec!["transfer(address,uint256)".to_string()]);

        let output = format_trace(&frame, &sigs, &empty_sigs(), &HashMap::new(), false);
        assert!(output.contains("transfer"), "expected decoded function name, got: {output}");
        assert!(output.contains("1000000"), "expected decoded amount, got: {output}");
        assert!(!output.contains("0xa9059cbb"), "should not show raw selector when decoded");
    }

    #[test]
    fn format_trace_falls_back_on_missing_signature() {
        let addr = address!("d8dA6BF26964aF9D7eEd9e03E53415D37aA96045");
        let frame = make_frame(CallKind::Call, Some(addr), &[0xde, 0xad, 0xbe, 0xef, 0x01], ExecutionStatus::Success, vec![]);

        let output = format_trace(&frame, &empty_sigs(), &empty_sigs(), &HashMap::new(), false);
        assert!(output.contains("0xdeadbeef"), "expected raw selector hex, got: {output}");
    }

    #[test]
    fn format_trace_falls_back_on_decode_failure() {
        let addr = address!("d8dA6BF26964aF9D7eEd9e03E53415D37aA96045");
        // Selector exists in map but calldata is too short to decode
        let frame = make_frame(CallKind::Call, Some(addr), &[0xa9, 0x05, 0x9c, 0xbb, 0x00], ExecutionStatus::Success, vec![]);

        let mut sigs = HashMap::new();
        sigs.insert([0xa9, 0x05, 0x9c, 0xbb], vec!["transfer(address,uint256)".to_string()]);

        let output = format_trace(&frame, &sigs, &empty_sigs(), &HashMap::new(), false);
        assert!(output.contains("0xa9059cbb"), "should fall back to raw selector on decode failure, got: {output}");
    }

    #[test]
    fn trace_shows_per_frame_storage_writes() {
        use evm::result::StorageWrite;
        use alloy_primitives::B256;

        let addr = address!("d8dA6BF26964aF9D7eEd9e03E53415D37aA96045");
        let mut frame = make_frame(CallKind::Call, Some(addr), &[0xde, 0xad, 0xbe, 0xef], ExecutionStatus::Success, vec![]);
        frame.storage_writes = vec![
            StorageWrite {
                address: addr,
                slot: B256::repeat_byte(0x03),
                before: U256::ZERO,
                after: U256::from(500),
            },
            StorageWrite {
                address: addr,
                slot: B256::repeat_byte(0x04),
                before: U256::ZERO,
                after: U256::from(1000),
            },
        ];

        let output = format_trace(&frame, &empty_sigs(), &empty_sigs(), &HashMap::new(), false);
        assert!(output.contains("sstore"), "expected sstore lines, got: {output}");
        assert!(output.contains("500"), "expected value 500, got: {output}");
        assert!(output.contains("1000"), "expected value 1000, got: {output}");
    }

    #[test]
    fn trace_no_storage_writes_shows_nothing() {
        let addr = address!("d8dA6BF26964aF9D7eEd9e03E53415D37aA96045");
        let frame = make_frame(CallKind::Call, Some(addr), &[0xde, 0xad, 0xbe, 0xef], ExecutionStatus::Success, vec![]);
        let output = format_trace(&frame, &empty_sigs(), &empty_sigs(), &HashMap::new(), false);
        assert!(!output.contains("sstore"), "should not contain sstore lines, got: {output}");
    }

    #[test]
    fn per_frame_and_net_storage_writes_independent() {
        use evm::result::{StorageWrite, ReplayMetadata, ReplayMode, SimulationResult};
        use alloy_primitives::B256;

        let addr = address!("d8dA6BF26964aF9D7eEd9e03E53415D37aA96045");
        let mut frame = make_frame(CallKind::Call, Some(addr), &[0xde, 0xad, 0xbe, 0xef], ExecutionStatus::Success, vec![]);
        frame.storage_writes = vec![
            StorageWrite { address: addr, slot: B256::repeat_byte(0x01), before: U256::ZERO, after: U256::from(1) },
            StorageWrite { address: addr, slot: B256::repeat_byte(0x01), before: U256::ZERO, after: U256::from(2) },
            StorageWrite { address: addr, slot: B256::repeat_byte(0x01), before: U256::ZERO, after: U256::from(3) },
            StorageWrite { address: addr, slot: B256::repeat_byte(0x02), before: U256::ZERO, after: U256::from(10) },
            StorageWrite { address: addr, slot: B256::repeat_byte(0x03), before: U256::ZERO, after: U256::from(20) },
        ];

        let net_writes = vec![
            StorageWrite { address: addr, slot: B256::repeat_byte(0x01), before: U256::ZERO, after: U256::from(3) },
            StorageWrite { address: addr, slot: B256::repeat_byte(0x02), before: U256::ZERO, after: U256::from(10) },
        ];

        let result = SimulationResult {
            status: ExecutionStatus::Success,
            gas_used: 50000,
            return_data: Bytes::new(),
            revert_data: None,
            created_address: None,
            logs: vec![],
            root_frame: Some(frame),
            storage_writes: net_writes,
            gas_profile: None,
            replay_metadata: ReplayMetadata {
                mode: ReplayMode::Exact,
                target_tx_hash: None,
                target_block_number: None,
                target_tx_index: None,
                prior_txs_replayed: 0,
                prior_replay_duration: None,
            },
        };

        assert_eq!(result.storage_writes.len(), 2);
        assert_eq!(result.root_frame.as_ref().unwrap().storage_writes.len(), 5);

        let trace = format_trace(result.root_frame.as_ref().unwrap(), &empty_sigs(), &empty_sigs(), &HashMap::new(), false);
        let sstore_count = trace.lines().filter(|l| l.contains("sstore")).count();
        assert_eq!(sstore_count, 5);
    }
}

