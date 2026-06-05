use std::{collections::HashSet, fmt::Display};

use alloy_primitives::{Address, B256, Bytes, U256};
use revm::{
    context::{
        CreateScheme,
        result::{ExecutionResult, HaltReason, Output},
    },
    interpreter::{CallScheme, InstructionResult},
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CallKind {
    Call,
    DelegateCall,
    StaticCall,
    CallCode,
    Create,
    Create2,
}

impl From<CallScheme> for CallKind {
    fn from(value: CallScheme) -> Self {
        match value {
            CallScheme::Call => CallKind::Call,
            CallScheme::CallCode => CallKind::CallCode,
            CallScheme::DelegateCall => CallKind::DelegateCall,
            CallScheme::StaticCall => CallKind::StaticCall,
        }
    }
}

impl From<CreateScheme> for CallKind {
    fn from(value: CreateScheme) -> Self {
        match value {
            CreateScheme::Create => CallKind::Create,
            CreateScheme::Create2 { .. } => CallKind::Create2,
            CreateScheme::Custom { .. } => CallKind::Create,
        }
    }
}

impl Display for CallKind {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            CallKind::Call => write!(f, "CALL"),
            CallKind::CallCode => write!(f, "CALLCODE"),
            CallKind::DelegateCall => write!(f, "DELEGATECALL"),
            CallKind::StaticCall => write!(f, "STATICCALL"),
            CallKind::Create => write!(f, "CREATE"),
            CallKind::Create2 => write!(f, "CREATE2"),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExecutionStatus {
    Success,
    Revert,
    Halt,
}

impl Display for ExecutionStatus {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ExecutionStatus::Success => write!(f, "success"),
            ExecutionStatus::Revert => write!(f, "revert"),
            ExecutionStatus::Halt => write!(f, "halt"),
        }
    }
}

impl ExecutionStatus {
    pub fn from_instruction_result(result: InstructionResult) -> Self {
        if result.is_ok() {
            return Self::Success;
        }

        if result.is_revert() {
            return Self::Revert;
        }

        Self::Halt
    }
}

#[derive(Debug, Clone)]
pub struct RawLogs {
    pub address: Address,
    pub topics: Vec<B256>,
    pub data: Bytes,
}

#[derive(Debug, Clone)]
pub struct StorageWrite {
    pub address: Address,
    pub slot: B256,
    pub before: U256,
    pub after: U256,
}

#[derive(Debug, Clone)]
pub struct OpcodeGasRecord {
    pub opcode: u8,
    pub gas_cost: u64,
    pub depth: usize,
}

#[derive(Debug, Clone)]
pub struct OpcodeGasSummary {
    pub opcode: u8,
    pub name: String,
    pub total_gas: u64,
    pub count: u64,
    pub percentage: f64,
}

#[derive(Debug, Clone)]
pub struct FrameGasSummary {
    pub depth: usize,
    pub kind: CallKind,
    pub target: Option<Address>,
    pub inclusive_gas: u64,
    pub exclusive_gas: u64,
    pub percentage: f64,
}

#[derive(Debug, Clone)]
pub struct GasHotspot {
    pub opcode: u8,
    pub name: String,
    pub gas_cost: u64,
    pub depth: usize,
}

#[derive(Debug, Clone)]
pub struct GasProfile {
    pub by_opcode: Vec<OpcodeGasSummary>,
    pub by_frame: Vec<FrameGasSummary>,
    pub hotspots: Vec<GasHotspot>,
    pub total_steps: u64,
}

#[derive(Debug, Clone)]
pub enum ReplayMode {
    Exact,
    Approximate,
}

impl Display for ReplayMode {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ReplayMode::Approximate => write!(f, "approximate"),
            ReplayMode::Exact => write!(f, "exact"),
        }
    }
}

#[derive(Debug, Clone)]
pub struct ReplayMetadata {
    /// Replay strategy used for this simulation.
    pub mode: ReplayMode,
    /// Transaction hash being replayed. `None` for call-style simulations.
    pub target_tx_hash: Option<B256>,
    /// Block containing the target transaction, when replaying a mined tx.
    pub target_block_number: Option<u64>,
    /// Position of the target transaction in its block.
    pub target_tx_index: Option<u64>,
    /// Number of prior transactions replayed in exact mode.
    pub prior_txs_replayed: u64,
    /// Wall-clock time spent replaying prior transactions.
    pub prior_replay_duration: Option<std::time::Duration>,
}

/// One node in the call trace tree.
///
/// A call frame is frame-level data: one CALL, CREATE, DELEGATECALL, etc. Its
/// gas, status, logs, return data, and children describe that frame only. It is
/// not the aggregate transaction result.
///
/// The call inspector will construct the root frame, push child frames as
/// internal calls occur, and return the full call tree.
#[derive(Debug, Clone)]
pub struct CallFrame {
    pub depth: usize,
    pub kind: CallKind,
    pub caller: Address,
    pub target: Option<Address>,
    pub code_address: Option<Address>,
    pub created_address: Option<Address>,
    pub value: U256,
    pub calldata: Bytes,
    pub return_data: Bytes,
    pub revert_data: Option<Bytes>,
    pub gas_limit: u64,
    pub gas_used: u64,
    pub success: ExecutionStatus,
    pub children: Vec<CallFrame>,
    pub logs: Vec<RawLogs>,
    pub storage_writes: Vec<StorageWrite>,
}

impl CallFrame {
    pub fn selector(&self) -> Option<[u8; 4]> {
        if self.is_create() {
            return None;
        }

        self.calldata.get(..4)?.try_into().ok()
    }

    pub fn is_create(&self) -> bool {
        self.kind == CallKind::Create2 || self.kind == CallKind::Create
    }

    pub fn total_frame_count(&self) -> usize {
        1 + self
            .children
            .iter()
            .map(Self::total_frame_count)
            .sum::<usize>()
    }

    pub fn create_frame_count(&self) -> usize {
        self.is_create() as usize
            + self
                .children
                .iter()
                .map(Self::create_frame_count)
                .sum::<usize>()
    }

    pub fn collect_selectors(&self) -> Vec<[u8; 4]> {
        let mut seen = HashSet::new();
        self.collect_selectors_inner(&mut seen);
        seen.into_iter().collect()
    }

    fn collect_selectors_inner(&self, seen: &mut HashSet<[u8; 4]>) {
        if let Some(sel) = self.selector() {
            seen.insert(sel);
        }
        for child in &self.children {
            child.collect_selectors_inner(seen);
        }
    }

    pub fn collect_revert_selectors(&self) -> Vec<[u8; 4]> {
        let mut seen = HashSet::new();
        self.collect_revert_selectors_inner(&mut seen);
        seen.into_iter().collect()
    }

    fn collect_revert_selectors_inner(&self, seen: &mut HashSet<[u8; 4]>) {
        if self.success == ExecutionStatus::Revert {
            if let Some(ref revert_data) = self.revert_data {
                if let Some(sel) = revert_data.get(..4) {
                    if let Ok(selector) = sel.try_into() {
                        seen.insert(selector);
                    }
                }
            }
        }
        for child in &self.children {
            child.collect_revert_selectors_inner(seen);
        }
    }

    pub fn collect_event_topics(&self) -> Vec<B256> {
        let mut seen = HashSet::new();
        self.collect_event_topics_inner(&mut seen);
        seen.into_iter().collect()
    }

    fn collect_event_topics_inner(&self, seen: &mut HashSet<B256>) {
        for log in &self.logs {
            if let Some(topic0) = log.topics.first() {
                seen.insert(*topic0);
            }
        }
        for child in &self.children {
            child.collect_event_topics_inner(seen);
        }
    }

    pub fn unique_addresses(&self) -> HashSet<Address> {
        let mut addresses = HashSet::new();

        if let Some(address) = self.code_address {
            addresses.insert(address);
        }

        if let Some(address) = self.created_address {
            addresses.insert(address);
        }

        for child in &self.children {
            addresses.extend(child.unique_addresses());
        }

        addresses
    }
}

#[derive(Debug)]
pub struct SimulationResult {
    /// Aggregate transaction status from Revm's `ExecutionResult`.
    pub status: ExecutionStatus,
    /// Receipt-comparable total transaction gas from `ResultGas::tx_gas_used()`.
    pub gas_used: u64,
    /// Final transaction output data.
    pub return_data: Bytes,
    /// Final transaction revert data, when the transaction reverted.
    pub revert_data: Option<Bytes>,
    /// Top-level contract address created by the transaction, when available.
    pub created_address: Option<Address>,
    /// Aggregate logs emitted by the whole transaction.
    pub logs: Vec<RawLogs>,
    /// Call trace tree root. `None` when no inspector is installed.
    ///
    /// The inspector-produced root frame represents the top-level call/create,
    /// not the transaction result.
    pub root_frame: Option<CallFrame>,
    pub storage_writes: Vec<StorageWrite>,
    pub gas_profile: Option<GasProfile>,
    pub replay_metadata: ReplayMetadata,
}

fn convert_logs(logs: Vec<alloy_primitives::Log>) -> Vec<RawLogs> {
    logs.into_iter()
        .map(|log| {
            let (topics, data) = log.data.split();
            RawLogs {
                address: log.address,
                topics,
                data,
            }
        })
        .collect()
}

/// Converts Revm's aggregate transaction result into a simulation result.
///
/// This does not take a `TxEnv` and does not construct a `CallFrame`. The call
/// trace root stays `None` until an inspector can populate it.
pub fn build_simulation_result(raw_output: ExecutionResult<HaltReason>) -> SimulationResult {
    let (status, gas_used, return_data, revert_data, logs, created_address) = match raw_output {
        ExecutionResult::Success {
            gas, logs, output, ..
        } => {
            let created_address = match &output {
                Output::Create(_, address) => *address,
                Output::Call(_) => None,
            };

            (
                ExecutionStatus::Success,
                gas.tx_gas_used(),
                output.into_data(),
                None,
                logs,
                created_address,
            )
        }
        ExecutionResult::Revert { gas, logs, output } => (
            ExecutionStatus::Revert,
            gas.tx_gas_used(),
            Bytes::new(),
            Some(output),
            logs,
            None,
        ),
        ExecutionResult::Halt { gas, logs, .. } => (
            ExecutionStatus::Halt,
            gas.tx_gas_used(),
            Bytes::new(),
            None,
            logs,
            None,
        ),
    };

    SimulationResult {
        status,
        gas_used,
        return_data,
        revert_data,
        created_address,
        logs: convert_logs(logs),
        root_frame: None,
        storage_writes: vec![],
        gas_profile: None,
        replay_metadata: ReplayMetadata {
            mode: ReplayMode::Approximate,
            target_tx_hash: None,
            target_block_number: None,
            target_tx_index: None,
            prior_txs_replayed: 0,
            prior_replay_duration: None,
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn call_kind_conversion_covers_all_call_scheme_variants() {
        assert_eq!(CallKind::from(CallScheme::Call), CallKind::Call);
        assert_eq!(CallKind::from(CallScheme::CallCode), CallKind::CallCode);
        assert_eq!(
            CallKind::from(CallScheme::DelegateCall),
            CallKind::DelegateCall
        );
        assert_eq!(CallKind::from(CallScheme::StaticCall), CallKind::StaticCall);
    }

    #[test]
    fn execution_status_from_instruction_result_classifies_success_revert_and_halt() {
        assert_eq!(
            ExecutionStatus::from_instruction_result(InstructionResult::Stop),
            ExecutionStatus::Success
        );
        assert_eq!(
            ExecutionStatus::from_instruction_result(InstructionResult::Revert),
            ExecutionStatus::Revert
        );
        assert_eq!(
            ExecutionStatus::from_instruction_result(InstructionResult::OutOfGas),
            ExecutionStatus::Halt
        );
    }

    fn make_frame(kind: CallKind, code_address: Address, children: Vec<CallFrame>) -> CallFrame {
        CallFrame {
            depth: 0,
            kind,
            caller: Address::ZERO,
            target: Some(code_address),
            code_address: Some(code_address),
            created_address: if kind == CallKind::Create || kind == CallKind::Create2 {
                Some(code_address)
            } else {
                None
            },
            value: U256::ZERO,
            calldata: Bytes::new(),
            return_data: Bytes::new(),
            revert_data: None,
            gas_limit: 100_000,
            gas_used: 21_000,
            success: ExecutionStatus::Success,
            children,
            logs: vec![],
            storage_writes: vec![],
        }
    }

    #[test]
    fn selector_extracts_first_four_bytes_for_call() {
        let mut frame = make_frame(CallKind::Call, Address::ZERO, vec![]);
        frame.calldata = Bytes::copy_from_slice(&[0xde, 0xad, 0xbe, 0xef, 0x01]);
        assert_eq!(frame.selector(), Some([0xde, 0xad, 0xbe, 0xef]));
    }

    #[test]
    fn selector_returns_none_for_short_calldata() {
        let mut frame = make_frame(CallKind::Call, Address::ZERO, vec![]);
        frame.calldata = Bytes::copy_from_slice(&[0xde, 0xad, 0xbe]);
        assert_eq!(frame.selector(), None);
    }

    #[test]
    fn selector_returns_none_for_empty_calldata() {
        let frame = make_frame(CallKind::Call, Address::ZERO, vec![]);
        assert_eq!(frame.selector(), None);
    }

    #[test]
    fn selector_returns_none_for_create_frame() {
        let mut frame = make_frame(CallKind::Create, Address::ZERO, vec![]);
        frame.calldata = Bytes::copy_from_slice(&[0xde, 0xad, 0xbe, 0xef]);
        assert_eq!(frame.selector(), None);
    }

    #[test]
    fn frame_counting_methods() {
        let addr_a = Address::repeat_byte(0x01);
        let addr_b = Address::repeat_byte(0x02);
        let addr_c = Address::repeat_byte(0x03);

        let grandchild = make_frame(CallKind::Create, addr_c, vec![]);
        let child = make_frame(CallKind::Call, addr_b, vec![grandchild]);
        let root = make_frame(CallKind::Call, addr_a, vec![child]);

        assert_eq!(root.total_frame_count(), 3);
        assert_eq!(root.create_frame_count(), 1);

        let addrs = root.unique_addresses();
        assert!(addrs.contains(&addr_a));
        assert!(addrs.contains(&addr_b));
        assert!(addrs.contains(&addr_c));
        assert_eq!(addrs.len(), 3);
    }

    #[test]
    fn collect_selectors_deduplicates() {
        let addr = Address::repeat_byte(0x01);
        let sel_a = [0xaa, 0xbb, 0xcc, 0xdd];
        let sel_b = [0x11, 0x22, 0x33, 0x44];

        let mut child1 = make_frame(CallKind::Call, addr, vec![]);
        child1.calldata = Bytes::copy_from_slice(&sel_a);
        let mut child2 = make_frame(CallKind::Call, addr, vec![]);
        child2.calldata = Bytes::copy_from_slice(&sel_a); // duplicate
        let mut child3 = make_frame(CallKind::Call, addr, vec![]);
        child3.calldata = Bytes::copy_from_slice(&sel_b);

        let mut root = make_frame(CallKind::Call, addr, vec![child1, child2, child3]);
        root.calldata = Bytes::copy_from_slice(&sel_b); // also duplicate of child3

        let selectors = root.collect_selectors();
        assert_eq!(selectors.len(), 2);
        assert!(selectors.contains(&sel_a));
        assert!(selectors.contains(&sel_b));
    }

    #[test]
    fn collect_event_topics_deduplicates() {
        let addr = Address::repeat_byte(0x01);
        let topic_a = B256::repeat_byte(0xaa);
        let topic_b = B256::repeat_byte(0xbb);

        let mut child1 = make_frame(CallKind::Call, addr, vec![]);
        child1.logs.push(RawLogs {
            address: addr,
            topics: vec![topic_a],
            data: Bytes::new(),
        });
        let mut child2 = make_frame(CallKind::Call, addr, vec![]);
        child2.logs.push(RawLogs {
            address: addr,
            topics: vec![topic_a], // duplicate
            data: Bytes::new(),
        });
        child2.logs.push(RawLogs {
            address: addr,
            topics: vec![topic_b],
            data: Bytes::new(),
        });

        let root = make_frame(CallKind::Call, addr, vec![child1, child2]);
        let topics = root.collect_event_topics();
        assert_eq!(topics.len(), 2);
        assert!(topics.contains(&topic_a));
        assert!(topics.contains(&topic_b));
    }

    #[test]
    fn collect_selectors_skips_create_frames() {
        let addr = Address::repeat_byte(0x01);
        let mut call_frame = make_frame(CallKind::Call, addr, vec![]);
        call_frame.calldata = Bytes::copy_from_slice(&[0xaa, 0xbb, 0xcc, 0xdd]);
        let mut create_frame = make_frame(CallKind::Create, addr, vec![]);
        create_frame.calldata = Bytes::copy_from_slice(&[0x60, 0x80, 0x60, 0x40]);

        let root = make_frame(CallKind::Call, addr, vec![call_frame, create_frame]);

        let selectors = root.collect_selectors();
        assert_eq!(selectors.len(), 1);
        assert!(selectors.contains(&[0xaa, 0xbb, 0xcc, 0xdd]));
    }
}
