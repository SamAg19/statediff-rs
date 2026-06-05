pub mod events;
pub mod gas_profile;
pub mod summary;
pub mod trace;

use std::io::IsTerminal;

use evm::chain::ChainConfig;

pub fn supports_color() -> bool {
    std::io::stdout().is_terminal()
}

pub fn native_amount_label(chain: &ChainConfig, amount: impl std::fmt::Display) -> String {
    format!("{amount} {}", chain.native_token_symbol)
}

#[cfg(test)]
mod tests {
    use evm::chain::ChainConfig;

    use super::*;

    const ETHEREUM: &str = "ethereum";

    #[test]
    fn native_amount_label_uses_chain_config_symbol() {
        let chain = ChainConfig::get_config(ETHEREUM).unwrap();

        assert_eq!(native_amount_label(&chain, "1.0"), "1.0 ETH");
    }
}
