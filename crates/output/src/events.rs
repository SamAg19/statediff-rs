use std::collections::HashMap;

use alloy_primitives::B256;
use decode::events::decode_event;
use evm::result::RawLogs;
use owo_colors::OwoColorize;

pub fn format_event(
    log: &RawLogs,
    event_sigs: &HashMap<B256, Vec<String>>,
    color: bool,
) -> String {
    if log.topics.is_empty() {
        return format!("Event (no topics, {} bytes data)", log.data.len());
    }

    let topic0 = log.topics[0];

    if let Some(candidates) = event_sigs.get(&topic0) {
        for candidate in candidates {
            if let Some(decoded) = decode_event(candidate, &log.topics, &log.data) {
                let name = if color {
                    decoded.name.yellow().to_string()
                } else {
                    decoded.name
                };

                let params: Vec<String> = decoded
                    .params
                    .iter()
                    .map(|p| {
                        let type_label = if p.hashed {
                            format!("{}#", p.type_name)
                        } else {
                            p.type_name.clone()
                        };
                        format!("{type_label}: {}", p.value)
                    })
                    .collect();

                return format!("emit {name}({})", params.join(", "));
            }
        }
    }

    let short_topic = format!("0x{}...", &format!("{topic0:x}")[..8]);
    format!("emit {short_topic} ({} bytes)", log.data.len())
}

#[cfg(test)]
mod tests {
    use alloy_primitives::{Bytes, keccak256};

    use super::*;

    fn transfer_topic() -> B256 {
        keccak256("Transfer(address,address,uint256)")
    }

    #[test]
    fn no_topics_shows_data_size() {
        let log = RawLogs {
            address: alloy_primitives::Address::ZERO,
            topics: vec![],
            data: Bytes::from(vec![0u8; 64]),
        };
        let result = format_event(&log, &HashMap::new(), false);
        assert_eq!(result, "Event (no topics, 64 bytes data)");
    }

    // Test 9.10: format_event with decoded event
    #[test]
    fn decoded_transfer_event() {
        let topic0 = transfer_topic();
        let sender = alloy_primitives::Address::repeat_byte(0x11);
        let recipient = alloy_primitives::Address::repeat_byte(0x22);

        let mut topic1 = [0u8; 32];
        topic1[12..].copy_from_slice(sender.as_ref());
        let mut topic2 = [0u8; 32];
        topic2[12..].copy_from_slice(recipient.as_ref());

        let amount = alloy_primitives::U256::from(1000u64);
        let data = Bytes::from(amount.to_be_bytes::<32>().to_vec());

        let log = RawLogs {
            address: alloy_primitives::Address::ZERO,
            topics: vec![topic0, B256::from(topic1), B256::from(topic2)],
            data,
        };

        let mut event_sigs = HashMap::new();
        event_sigs.insert(topic0, vec!["Transfer(address,address,uint256)".to_string()]);

        let result = format_event(&log, &event_sigs, false);
        assert!(result.contains("Transfer"), "expected Transfer, got: {result}");
        assert!(result.contains("1000"), "expected amount, got: {result}");
        assert!(result.starts_with("emit "));
    }

    #[test]
    fn unknown_topic_shows_truncated_hash() {
        let log = RawLogs {
            address: alloy_primitives::Address::ZERO,
            topics: vec![B256::repeat_byte(0xab)],
            data: Bytes::from(vec![0u8; 32]),
        };
        let result = format_event(&log, &HashMap::new(), false);
        assert!(result.starts_with("emit 0x"));
        assert!(result.contains("32 bytes"));
    }
}
