use evm::result::GasProfile;
use owo_colors::OwoColorize;

pub fn format_number(n: u64) -> String {
    let s = n.to_string();
    let bytes = s.as_bytes();
    let mut result = String::with_capacity(s.len() + s.len() / 3);
    for (i, &b) in bytes.iter().enumerate() {
        if i > 0 && (bytes.len() - i) % 3 == 0 {
            result.push(',');
        }
        result.push(b as char);
    }
    result
}

fn colorize(text: &str, color_fn: impl Fn(&str) -> String, enabled: bool) -> String {
    if enabled {
        color_fn(text)
    } else {
        text.to_string()
    }
}

pub fn format_opcode_gas_table(profile: &GasProfile, color: bool) -> String {
    let mut buf = String::new();
    let header = colorize("── Gas by Opcode (top 20) ──", |s| s.cyan().to_string(), color);
    buf.push_str(&format!("{header}\n"));
    buf.push_str(&format!(
        "  {:<14} {:>12} {:>8} {:>10}\n",
        "Opcode", "Gas", "Count", "% of Total"
    ));

    for entry in profile.by_opcode.iter().take(20) {
        let name = colorize(&entry.name, |s| s.yellow().to_string(), color);
        buf.push_str(&format!(
            "  {:<14} {:>12} {:>8} {:>9.2}%\n",
            name,
            format_number(entry.total_gas),
            format_number(entry.count),
            entry.percentage,
        ));
    }

    buf.push_str(&format!("  Total Steps: {}\n", format_number(profile.total_steps)));
    buf
}

pub fn format_frame_gas_table(profile: &GasProfile, color: bool) -> String {
    let mut buf = String::new();
    let header = colorize("── Gas by Frame ──", |s| s.cyan().to_string(), color);
    buf.push_str(&format!("{header}\n"));
    buf.push_str(&format!(
        "  {:<40} {:>12} {:>12} {:>8}\n",
        "Frame", "Inclusive", "Exclusive", "%"
    ));

    for entry in &profile.by_frame {
        let indent = "  ".repeat(entry.depth.saturating_sub(1));
        let addr = entry
            .target
            .map(|a| short_address(&a))
            .unwrap_or_else(|| "???".to_string());
        let kind = colorize(&entry.kind.to_string(), |s| s.cyan().to_string(), color);
        let label = format!("{indent}{kind} {addr}");
        buf.push_str(&format!(
            "  {:<40} {:>12} {:>12} {:>7.1}%\n",
            label,
            format_number(entry.inclusive_gas),
            format_number(entry.exclusive_gas),
            entry.percentage,
        ));
    }

    buf
}

pub fn format_hotspots(profile: &GasProfile, color: bool) -> String {
    let mut buf = String::new();
    let header = colorize("── Gas Hotspots (top 10) ──", |s| s.cyan().to_string(), color);
    buf.push_str(&format!("{header}\n"));
    buf.push_str(&format!(
        "  {:<4} {:<14} {:>12} {:>6}\n",
        "#", "Opcode", "Gas", "Depth"
    ));

    for (i, hotspot) in profile.hotspots.iter().enumerate() {
        let name = colorize(&hotspot.name, |s| s.yellow().to_string(), color);
        buf.push_str(&format!(
            "  {:<4} {:<14} {:>12} {:>6}\n",
            i + 1,
            name,
            format_number(hotspot.gas_cost),
            hotspot.depth,
        ));
    }

    buf
}

pub fn format_gas_profile(profile: &GasProfile, color: bool) -> String {
    let mut buf = String::new();
    buf.push_str(&format_opcode_gas_table(profile, color));
    buf.push('\n');
    buf.push_str(&format_frame_gas_table(profile, color));
    buf.push('\n');
    buf.push_str(&format_hotspots(profile, color));
    buf
}

fn short_address(addr: &alloy_primitives::Address) -> String {
    let full = addr.to_checksum(None);
    if full.len() > 12 {
        format!("{}…{}", &full[..6], &full[full.len() - 4..])
    } else {
        full
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use evm::result::{
        CallKind, FrameGasSummary, GasHotspot, GasProfile, OpcodeGasSummary,
    };
    use alloy_primitives::Address;

    fn sample_profile() -> GasProfile {
        GasProfile {
            by_opcode: vec![
                OpcodeGasSummary {
                    opcode: 0x55,
                    name: "SSTORE".to_string(),
                    total_gas: 45000,
                    count: 3,
                    percentage: 91.46,
                },
                OpcodeGasSummary {
                    opcode: 0x54,
                    name: "SLOAD".to_string(),
                    total_gas: 4200,
                    count: 2,
                    percentage: 8.54,
                },
            ],
            by_frame: vec![FrameGasSummary {
                depth: 1,
                kind: CallKind::Call,
                target: Some(Address::repeat_byte(0x01)),
                inclusive_gas: 49200,
                exclusive_gas: 49200,
                percentage: 100.0,
            }],
            hotspots: vec![GasHotspot {
                opcode: 0x55,
                name: "SSTORE".to_string(),
                gas_cost: 20000,
                depth: 1,
            }],
            total_steps: 5,
        }
    }

    #[test]
    fn format_number_thousands_separators() {
        assert_eq!(format_number(0), "0");
        assert_eq!(format_number(999), "999");
        assert_eq!(format_number(1000), "1,000");
        assert_eq!(format_number(1234567), "1,234,567");
        assert_eq!(format_number(u64::MAX), "18,446,744,073,709,551,615");
    }

    #[test]
    fn format_gas_profile_contains_expected_sections() {
        let profile = sample_profile();
        let output = format_gas_profile(&profile, false);
        assert!(output.contains("Gas by Opcode"));
        assert!(output.contains("Gas by Frame"));
        assert!(output.contains("Gas Hotspots"));
        assert!(output.contains("SSTORE"));
    }

    #[test]
    fn format_gas_profile_color_disabled_no_ansi() {
        let profile = sample_profile();
        let output = format_gas_profile(&profile, false);
        assert!(!output.contains("\x1b["));
    }
}
