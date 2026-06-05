use std::collections::HashMap;

use revm::interpreter::bytecode::opcode::OpCode;

use crate::result::{
    CallFrame, FrameGasSummary, GasHotspot, GasProfile, OpcodeGasRecord, OpcodeGasSummary,
};

pub fn opcode_name(byte: u8) -> String {
    match OpCode::new(byte) {
        Some(op) => op.as_str().to_string(),
        None => format!("UNKNOWN(0x{byte:02x})"),
    }
}

pub fn aggregate_by_opcode(records: &[OpcodeGasRecord]) -> Vec<OpcodeGasSummary> {
    let mut map: HashMap<u8, (u64, u64)> = HashMap::new();
    for record in records {
        let entry = map.entry(record.opcode).or_insert((0, 0));
        entry.0 += record.gas_cost;
        entry.1 += 1;
    }

    let total_gas: u64 = map.values().map(|(gas, _)| gas).sum();

    let mut summaries: Vec<OpcodeGasSummary> = map
        .into_iter()
        .map(|(opcode, (gas, count))| OpcodeGasSummary {
            opcode,
            name: opcode_name(opcode),
            total_gas: gas,
            count,
            percentage: if total_gas > 0 {
                (gas as f64 / total_gas as f64) * 100.0
            } else {
                0.0
            },
        })
        .collect();

    summaries.sort_by(|a, b| b.total_gas.cmp(&a.total_gas));
    summaries
}

pub fn aggregate_by_frame(frame: &CallFrame, total_tx_gas: u64) -> Vec<FrameGasSummary> {
    let children_gas: u64 = frame.children.iter().map(|c| c.gas_used).sum();
    let exclusive_gas = frame.gas_used.saturating_sub(children_gas);
    let percentage = if total_tx_gas > 0 {
        (frame.gas_used as f64 / total_tx_gas as f64) * 100.0
    } else {
        0.0
    };

    let mut result = vec![FrameGasSummary {
        depth: frame.depth,
        kind: frame.kind,
        target: frame.target,
        inclusive_gas: frame.gas_used,
        exclusive_gas,
        percentage,
    }];

    for child in &frame.children {
        result.extend(aggregate_by_frame(child, total_tx_gas));
    }

    result
}

pub fn extract_hotspots(records: &[OpcodeGasRecord], top_n: usize) -> Vec<GasHotspot> {
    let mut sorted: Vec<&OpcodeGasRecord> = records.iter().collect();
    sorted.sort_by(|a, b| b.gas_cost.cmp(&a.gas_cost));

    sorted
        .into_iter()
        .take(top_n)
        .map(|r| GasHotspot {
            opcode: r.opcode,
            name: opcode_name(r.opcode),
            gas_cost: r.gas_cost,
            depth: r.depth,
        })
        .collect()
}

pub fn build_gas_profile(
    records: &[OpcodeGasRecord],
    root_frame: &CallFrame,
    total_tx_gas: u64,
) -> GasProfile {
    GasProfile {
        by_opcode: aggregate_by_opcode(records),
        by_frame: aggregate_by_frame(root_frame, total_tx_gas),
        hotspots: extract_hotspots(records, 10),
        total_steps: records.len() as u64,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloy_primitives::{Address, Bytes, U256};
    use crate::result::{CallKind, ExecutionStatus};

    fn make_frame(kind: CallKind, gas_used: u64, depth: usize, children: Vec<CallFrame>) -> CallFrame {
        CallFrame {
            depth,
            kind,
            caller: Address::ZERO,
            target: Some(Address::repeat_byte(0x01)),
            code_address: Some(Address::repeat_byte(0x01)),
            created_address: None,
            value: U256::ZERO,
            calldata: Bytes::new(),
            return_data: Bytes::new(),
            revert_data: None,
            gas_limit: gas_used,
            gas_used,
            success: ExecutionStatus::Success,
            children,
            logs: vec![],
            storage_writes: vec![],
        }
    }

    #[test]
    fn aggregate_by_opcode_basic() {
        let records = vec![
            OpcodeGasRecord { opcode: 0x55, gas_cost: 20000, depth: 1 },
            OpcodeGasRecord { opcode: 0x55, gas_cost: 20000, depth: 1 },
            OpcodeGasRecord { opcode: 0x55, gas_cost: 5000, depth: 1 },
            OpcodeGasRecord { opcode: 0x54, gas_cost: 2100, depth: 1 },
            OpcodeGasRecord { opcode: 0x54, gas_cost: 2100, depth: 1 },
            OpcodeGasRecord { opcode: 0x01, gas_cost: 3, depth: 1 },
        ];
        let result = aggregate_by_opcode(&records);
        assert_eq!(result.len(), 3);
        assert_eq!(result[0].name, "SSTORE");
        assert_eq!(result[0].total_gas, 45000);
        assert_eq!(result[0].count, 3);
        assert_eq!(result[1].name, "SLOAD");
        assert_eq!(result[1].total_gas, 4200);
        assert_eq!(result[1].count, 2);
        assert_eq!(result[2].name, "ADD");
        assert_eq!(result[2].total_gas, 3);
        assert_eq!(result[2].count, 1);
        let total_pct: f64 = result.iter().map(|s| s.percentage).sum();
        assert!((total_pct - 100.0).abs() < 0.01);
    }

    #[test]
    fn aggregate_by_opcode_empty() {
        let result = aggregate_by_opcode(&[]);
        assert!(result.is_empty());
    }

    #[test]
    fn aggregate_by_opcode_all_zero_cost() {
        let records = vec![
            OpcodeGasRecord { opcode: 0x01, gas_cost: 0, depth: 1 },
            OpcodeGasRecord { opcode: 0x02, gas_cost: 0, depth: 1 },
        ];
        let result = aggregate_by_opcode(&records);
        for entry in &result {
            assert_eq!(entry.percentage, 0.0);
        }
    }

    #[test]
    fn aggregate_by_frame_single() {
        let root = make_frame(CallKind::Call, 21000, 1, vec![]);
        let result = aggregate_by_frame(&root, 21000);
        assert_eq!(result.len(), 1);
        assert_eq!(result[0].inclusive_gas, 21000);
        assert_eq!(result[0].exclusive_gas, 21000);
        assert!((result[0].percentage - 100.0).abs() < 0.01);
    }

    #[test]
    fn aggregate_by_frame_nested() {
        let grandchild = make_frame(CallKind::Call, 30000, 3, vec![]);
        let child_a = make_frame(CallKind::Call, 60000, 2, vec![grandchild]);
        let child_b = make_frame(CallKind::StaticCall, 25000, 2, vec![]);
        let root = make_frame(CallKind::Call, 100000, 1, vec![child_a, child_b]);

        let result = aggregate_by_frame(&root, 100000);
        assert_eq!(result.len(), 4);
        // root: exclusive = 100000 - 60000 - 25000 = 15000
        assert_eq!(result[0].exclusive_gas, 15000);
        // child_a: exclusive = 60000 - 30000 = 30000
        assert_eq!(result[1].exclusive_gas, 30000);
        // grandchild: exclusive = 30000
        assert_eq!(result[2].exclusive_gas, 30000);
        // child_b: exclusive = 25000
        assert_eq!(result[3].exclusive_gas, 25000);
        assert!((result[0].percentage - 100.0).abs() < 0.01);
    }

    #[test]
    fn aggregate_by_frame_zero_total_gas() {
        let root = make_frame(CallKind::Call, 21000, 1, vec![]);
        let result = aggregate_by_frame(&root, 0);
        assert_eq!(result[0].percentage, 0.0);
    }

    #[test]
    fn aggregate_by_frame_children_exceed_parent() {
        let child_a = make_frame(CallKind::Call, 30000, 2, vec![]);
        let child_b = make_frame(CallKind::Call, 30000, 2, vec![]);
        let root = make_frame(CallKind::Call, 50000, 1, vec![child_a, child_b]);

        let result = aggregate_by_frame(&root, 50000);
        assert_eq!(result[0].exclusive_gas, 0);
    }

    #[test]
    fn extract_hotspots_returns_top_n() {
        let records: Vec<OpcodeGasRecord> = (0..20)
            .map(|i| OpcodeGasRecord {
                opcode: 0x01,
                gas_cost: (i + 1) * 100,
                depth: 1,
            })
            .collect();
        let result = extract_hotspots(&records, 5);
        assert_eq!(result.len(), 5);
        assert_eq!(result[0].gas_cost, 2000);
        assert_eq!(result[4].gas_cost, 1600);
    }

    #[test]
    fn extract_hotspots_fewer_than_n() {
        let records = vec![
            OpcodeGasRecord { opcode: 0x01, gas_cost: 100, depth: 1 },
            OpcodeGasRecord { opcode: 0x02, gas_cost: 200, depth: 1 },
            OpcodeGasRecord { opcode: 0x03, gas_cost: 300, depth: 1 },
        ];
        let result = extract_hotspots(&records, 10);
        assert_eq!(result.len(), 3);
    }

    #[test]
    fn opcode_name_unknown_byte() {
        assert_eq!(opcode_name(0xef), "UNKNOWN(0xef)");
    }

    #[test]
    fn opcode_name_known_byte() {
        assert_eq!(opcode_name(0x55), "SSTORE");
    }
}
