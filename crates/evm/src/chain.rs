use revm::primitives::hardfork::SpecId;

use crate::error::ChainError;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HardforkActivation {
    Block(u64),
    Timestamp(u64),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ChainConfig {
    pub chain_id: u64,
    pub short_name: &'static str,
    pub display_name: &'static str,
    pub native_token_symbol: &'static str,
    pub transaction_explorer_base_url: &'static str,
    pub exact_replay_supported: bool,
    pub approximate_replay_supported: bool,
    pub default_max_prior_txs: u64,
    hardfork_schedule: &'static [HardforkRange],
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HardforkRange {
    pub name: &'static str,
    pub activation_block: HardforkActivation,
    pub spec_id: SpecId,
}

impl ChainConfig {
    pub fn get_config(chain: &str) -> Option<Self> {
        match chain {
            "ethereum" => Some(Self {
                chain_id: 1,
                short_name: "ethereum",
                display_name: "Ethereum Mainnet",
                native_token_symbol: "ETH",
                transaction_explorer_base_url: "https://etherscan.io/tx/",
                exact_replay_supported: true,
                approximate_replay_supported: true,
                default_max_prior_txs: 200,
                hardfork_schedule: ETHEREUM_MAINNET_HARDFORKS,
            }),
            _ => None,
        }
    }

    pub fn spec_for_block(&self, block_number: u64, timestamp: u64) -> Result<SpecId, ChainError> {
        for hardfork in self.hardfork_schedule.iter().rev() {
            match hardfork.activation_block {
                HardforkActivation::Block(fork_block) => {
                    if block_number >= fork_block {
                        return Ok(hardfork.spec_id);
                    }
                }
                HardforkActivation::Timestamp(fork_timestamp) => {
                    if timestamp >= fork_timestamp {
                        return Ok(hardfork.spec_id);
                    }
                }
            }
        }

        Err(ChainError::UnsupportedSpecForBlock)
    }
}

const ETHEREUM_MAINNET_HARDFORKS: &[HardforkRange] = &[
    HardforkRange {
        name: "London",
        activation_block: HardforkActivation::Block(12_965_000),
        spec_id: SpecId::LONDON,
    },
    HardforkRange {
        name: "Paris/Merge",
        activation_block: HardforkActivation::Block(15_537_394),
        spec_id: SpecId::MERGE,
    },
    HardforkRange {
        name: "Shanghai",
        activation_block: HardforkActivation::Timestamp(1_681_338_455),
        spec_id: SpecId::SHANGHAI,
    },
    HardforkRange {
        name: "Cancun",
        activation_block: HardforkActivation::Timestamp(1_710_338_135),
        spec_id: SpecId::CANCUN,
    },
    HardforkRange {
        name: "Prague",
        activation_block: HardforkActivation::Timestamp(1_746_612_311),
        spec_id: SpecId::PRAGUE,
    },
    HardforkRange {
        name: "Osaka",
        activation_block: HardforkActivation::Timestamp(1_764_798_551),
        spec_id: SpecId::OSAKA,
    },
];

#[cfg(test)]
mod tests {
    use super::*;

    const LONDON_BLOCK: u64 = 12_965_000;
    const MERGE_BLOCK: u64 = 15_537_394;
    const SHANGHAI_TIMESTAMP: u64 = 1_681_338_455;
    const CANCUN_TIMESTAMP: u64 = 1_710_338_135;
    const PRAGUE_TIMESTAMP: u64 = 1_746_612_311;

    fn ethereum_config() -> ChainConfig {
        ChainConfig::get_config("ethereum").expect("ethereum chain config should exist")
    }

    #[test]
    fn block_activated_forks_use_block_number() {
        let config = ethereum_config();

        assert_eq!(
            config.spec_for_block(LONDON_BLOCK, 0).ok(),
            Some(SpecId::LONDON)
        );

        assert_eq!(
            config
                .spec_for_block(MERGE_BLOCK - 1, SHANGHAI_TIMESTAMP - 1)
                .ok(),
            Some(SpecId::LONDON)
        );

        assert_eq!(
            config
                .spec_for_block(MERGE_BLOCK, SHANGHAI_TIMESTAMP - 1)
                .ok(),
            Some(SpecId::MERGE)
        );
    }

    #[test]
    fn timestamp_activated_forks_use_timestamp() {
        let config = ethereum_config();

        assert_eq!(
            config.spec_for_block(MERGE_BLOCK, SHANGHAI_TIMESTAMP).ok(),
            Some(SpecId::SHANGHAI)
        );

        assert_eq!(
            config.spec_for_block(19_426_587, CANCUN_TIMESTAMP).ok(),
            Some(SpecId::CANCUN)
        );

        assert_eq!(
            config.spec_for_block(22_431_084, PRAGUE_TIMESTAMP).ok(),
            Some(SpecId::PRAGUE)
        );
    }

    #[test]
    fn timestamp_activated_forks_return_previous_spec_one_second_before() {
        let config = ethereum_config();

        assert_eq!(
            config
                .spec_for_block(MERGE_BLOCK, SHANGHAI_TIMESTAMP - 1)
                .ok(),
            Some(SpecId::MERGE)
        );

        assert_eq!(
            config.spec_for_block(19_426_586, CANCUN_TIMESTAMP - 1).ok(),
            Some(SpecId::SHANGHAI)
        );

        assert_eq!(
            config.spec_for_block(22_431_083, PRAGUE_TIMESTAMP - 1).ok(),
            Some(SpecId::CANCUN)
        );
    }

    #[test]
    fn mid_range_cancun_era_block_and_timestamp_returns_cancun() {
        let config = ethereum_config();

        assert_eq!(
            config.spec_for_block(20_000_000, 1_716_504_311).ok(),
            Some(SpecId::CANCUN)
        );
    }

    #[test]
    fn pre_london_block_returns_unsupported_block() {
        let config = ethereum_config();

        assert!(matches!(
            config.spec_for_block(LONDON_BLOCK - 1, 0),
            Err(ChainError::UnsupportedSpecForBlock)
        ));
    }
}
