use alloy_primitives::{Address, B256, Bytes, Log, U256};
use revm::{
    Inspector,
    context::result::{ExecutionResult, HaltReason, Output},
    handler::MainnetContext,
    interpreter::{
        CallInputs, CallOutcome, CreateInputs, CreateOutcome, Interpreter,
        interpreter_types::{Jumps, InputsTr},
    },
};

use crate::{
    fork_db::ForkDB,
    result::{CallFrame, CallKind, ExecutionStatus, OpcodeGasRecord, RawLogs, StorageWrite},
};

#[derive(Debug, Clone)]
pub struct CallTraceInspector {
    pub frame_stack: Vec<CallFrame>,
    pub depth: usize,
    pub gas_remaining_before: u64,
    pub current_opcode: u8,
    pub opcode_records: Vec<OpcodeGasRecord>,
    pub pending_sstore: Option<(Address, U256, U256)>,
}

impl CallTraceInspector {
    pub fn new() -> Self {
        Self {
            frame_stack: vec![],
            depth: 0,
            gas_remaining_before: 0,
            current_opcode: 0,
            opcode_records: vec![],
            pending_sstore: None,
        }
    }

    pub fn take_opcode_records(&mut self) -> Vec<OpcodeGasRecord> {
        std::mem::take(&mut self.opcode_records)
    }

    pub fn reset_for_target_tx(&mut self) {
        self.frame_stack.clear();
        self.depth = 0;
        self.gas_remaining_before = 0;
        self.current_opcode = 0;
        self.opcode_records.clear();
        self.pending_sstore = None;
    }

    pub fn init_root_frame(
        &mut self,
        caller: Address,
        target: Option<Address>,
        kind: CallKind,
        value: U256,
        calldata: Bytes,
        gas_limit: u64,
    ) {
        let root_frame = CallFrame {
            depth: 1,
            kind,
            caller,
            target,
            code_address: target,
            created_address: None,
            value,
            calldata,
            return_data: Bytes::new(),
            revert_data: None,
            gas_limit,
            gas_used: 0,
            success: ExecutionStatus::Success,
            children: vec![],
            logs: vec![],
            storage_writes: vec![],
        };
        self.frame_stack.push(root_frame);
        self.depth = 1;
    }

    pub fn take_root_frame(&mut self) -> Option<CallFrame> {
        if self.frame_stack.len() == 1 {
            return self.frame_stack.pop();
        }

        None
    }
}

impl Inspector<MainnetContext<ForkDB>> for CallTraceInspector {
    fn step(&mut self, interp: &mut Interpreter, _context: &mut MainnetContext<ForkDB>) {
        self.current_opcode = interp.bytecode.opcode();
        self.gas_remaining_before = interp.gas.remaining();

        if self.current_opcode == 0x55 {
            if let (Ok(slot), Ok(value)) = (interp.stack.peek(0), interp.stack.peek(1)) {
                let address = interp.input.target_address();
                self.pending_sstore = Some((address, slot, value));
            }
        }
    }

    fn step_end(&mut self, interp: &mut Interpreter, _context: &mut MainnetContext<ForkDB>) {
        let gas_cost = self.gas_remaining_before.saturating_sub(interp.gas.remaining());
        self.opcode_records.push(OpcodeGasRecord {
            opcode: self.current_opcode,
            gas_cost,
            depth: self.depth,
        });

        if let Some((address, slot, value)) = self.pending_sstore.take() {
            if let Some(frame) = self.frame_stack.last_mut() {
                frame.storage_writes.push(StorageWrite {
                    address,
                    slot: B256::from(slot.to_be_bytes::<32>()),
                    before: U256::ZERO,
                    after: value,
                });
            }
        }
    }

    fn call(
        &mut self,
        context: &mut MainnetContext<ForkDB>,
        inputs: &mut CallInputs,
    ) -> Option<CallOutcome> {
        let calldata = inputs.input.bytes(context);

        self.depth += 1;

        let call_frame = CallFrame {
            depth: self.depth,
            kind: CallKind::from(inputs.scheme),
            caller: inputs.caller,
            target: Some(inputs.target_address),
            code_address: Some(inputs.bytecode_address),
            created_address: None,
            value: inputs.value.get(),
            calldata,
            return_data: Bytes::new(),
            revert_data: None,
            gas_limit: inputs.gas_limit,
            gas_used: 0,
            success: ExecutionStatus::Success,
            children: vec![],
            logs: vec![],
            storage_writes: vec![],
        };

        self.frame_stack.push(call_frame);

        None
    }

    fn call_end(
        &mut self,
        _context: &mut MainnetContext<ForkDB>,
        _inputs: &CallInputs,
        outcome: &mut CallOutcome,
    ) {
        self.depth = self.depth.saturating_sub(1);

        if let Some(mut frame) = self.frame_stack.pop() {
            frame.gas_used = outcome.result.gas.total_gas_spent();
            frame.success = ExecutionStatus::from_instruction_result(outcome.result.result);

            if frame.success == ExecutionStatus::Success {
                frame.return_data = outcome.result.output.clone();
            } else if frame.success == ExecutionStatus::Revert {
                frame.revert_data = Some(outcome.result.output.clone());
            }

            if self.frame_stack.is_empty() {
                self.frame_stack.push(frame);
            } else {
                let parent_index = self.frame_stack.len() - 1;
                self.frame_stack[parent_index].children.push(frame);
            }
        }
    }

    fn log(&mut self, _context: &mut MainnetContext<ForkDB>, log: Log) {
        if let Some(frame) = self.frame_stack.last_mut() {
            frame.logs.push(RawLogs {
                address: log.address,
                topics: log.data.topics().to_vec(),
                data: log.data.data.clone(),
            });
        } else {
            tracing::debug!("log emitted with empty frame stack, discarding");
        }
    }

    fn create(
        &mut self,
        _context: &mut MainnetContext<ForkDB>,
        inputs: &mut CreateInputs,
    ) -> Option<CreateOutcome> {
        self.depth += 1;

        if self.depth == 2 && self.frame_stack.len() == 1 {
            return None;
        }

        let call_frame = CallFrame {
            depth: self.depth,
            kind: CallKind::from(inputs.scheme()),
            caller: inputs.caller(),
            target: None,
            code_address: None,
            created_address: None,
            value: inputs.value(),
            calldata: inputs.init_code().clone(),
            return_data: Bytes::new(),
            revert_data: None,
            gas_limit: inputs.gas_limit(),
            gas_used: 0,
            success: ExecutionStatus::Success,
            children: vec![],
            logs: vec![],
            storage_writes: vec![],
        };

        self.frame_stack.push(call_frame);

        None
    }

    fn create_end(
        &mut self,
        _context: &mut MainnetContext<ForkDB>,
        _inputs: &CreateInputs,
        outcome: &mut CreateOutcome,
    ) {
        self.depth = self.depth.saturating_sub(1);

        if let Some(mut frame) = self.frame_stack.pop() {
            frame.gas_used = outcome.result.gas.total_gas_spent();
            frame.success = ExecutionStatus::from_instruction_result(outcome.result.result);
            frame.created_address = outcome.address;
            frame.target = outcome.address;

            if frame.success == ExecutionStatus::Success {
                frame.return_data = outcome.result.output.clone();
            } else if frame.success == ExecutionStatus::Revert {
                frame.revert_data = Some(outcome.result.output.clone());
            }

            if self.frame_stack.is_empty() {
                self.frame_stack.push(frame);
            } else {
                let parent_index = self.frame_stack.len() - 1;
                self.frame_stack[parent_index].children.push(frame);
            }
        }
    }
}

pub fn finalize_root_frame(call_frame: &mut CallFrame, result: &ExecutionResult<HaltReason>) {
    match result {
        ExecutionResult::Halt { gas, .. } => {
            call_frame.success = ExecutionStatus::Halt;
            call_frame.gas_used = gas.tx_gas_used();
        }
        ExecutionResult::Revert { gas, output, .. } => {
            call_frame.success = ExecutionStatus::Revert;
            call_frame.gas_used = gas.tx_gas_used();
            call_frame.revert_data = Some(output.clone());
        }
        ExecutionResult::Success { gas, output, .. } => {
            call_frame.success = ExecutionStatus::Success;
            call_frame.gas_used = gas.tx_gas_used();
            match output {
                Output::Call(data) => {
                    call_frame.return_data = data.clone();
                }
                Output::Create(data, addr) => {
                    call_frame.return_data = data.clone();
                    call_frame.created_address = *addr;
                    call_frame.target = *addr;
                    call_frame.code_address = *addr;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const CALLER: Address = Address::repeat_byte(0x11);
    const TARGET: Address = Address::repeat_byte(0x22);
    const GAS_LIMIT: u64 = 50_000;

    fn calldata() -> Bytes {
        Bytes::from(vec![0xde, 0xad, 0xbe, 0xef])
    }

    fn init_test_root(inspector: &mut CallTraceInspector) {
        inspector.init_root_frame(
            CALLER,
            Some(TARGET),
            CallKind::Call,
            U256::from(42),
            calldata(),
            GAS_LIMIT,
        );
    }

    #[test]
    fn root_frame_init_and_take_returns_expected_frame() {
        let mut inspector = CallTraceInspector::new();

        init_test_root(&mut inspector);
        let frame = inspector
            .take_root_frame()
            .expect("root frame should be available");

        assert_eq!(frame.caller, CALLER);
        assert_eq!(frame.target, Some(TARGET));
        assert_eq!(frame.code_address, Some(TARGET));
        assert_eq!(frame.kind, CallKind::Call);
        assert_eq!(frame.value, U256::from(42));
        assert_eq!(frame.calldata, calldata());
        assert_eq!(frame.gas_limit, GAS_LIMIT);
        assert!(frame.children.is_empty());
    }

    #[test]
    fn root_frame_without_inspector_calls_has_no_children() {
        let mut inspector = CallTraceInspector::new();

        init_test_root(&mut inspector);
        let frame = inspector
            .take_root_frame()
            .expect("root frame should be available");

        assert!(frame.children.is_empty());
    }

    #[test]
    fn take_root_frame_returns_none_on_bad_state() {
        let mut empty_inspector = CallTraceInspector::new();
        assert!(empty_inspector.take_root_frame().is_none());

        let mut stacked_inspector = CallTraceInspector::new();
        init_test_root(&mut stacked_inspector);
        init_test_root(&mut stacked_inspector);

        assert!(stacked_inspector.take_root_frame().is_none());
        assert_eq!(stacked_inspector.frame_stack.len(), 2);
    }

    #[test]
    fn new_inspector_has_empty_gas_profiling_state() {
        let inspector = CallTraceInspector::new();
        assert!(inspector.opcode_records.is_empty());
        assert_eq!(inspector.gas_remaining_before, 0);
        assert_eq!(inspector.current_opcode, 0);
        assert!(inspector.pending_sstore.is_none());
    }

    #[test]
    fn reset_for_target_tx_clears_all_state() {
        let mut inspector = CallTraceInspector::new();
        init_test_root(&mut inspector);
        inspector.depth = 3;
        inspector.gas_remaining_before = 50000;
        inspector.current_opcode = 0x55;
        inspector.opcode_records.push(OpcodeGasRecord {
            opcode: 0x01,
            gas_cost: 3,
            depth: 1,
        });
        inspector.pending_sstore = Some((Address::ZERO, U256::from(1), U256::from(2)));

        inspector.reset_for_target_tx();

        assert!(inspector.frame_stack.is_empty());
        assert_eq!(inspector.depth, 0);
        assert!(inspector.opcode_records.is_empty());
        assert_eq!(inspector.current_opcode, 0);
        assert_eq!(inspector.gas_remaining_before, 0);
        assert!(inspector.pending_sstore.is_none());
    }
}
