use std::path::Path;

use crate::assembler::{AddrList, LinkState, adrlist_to_bitstream};
use crate::preprocessor::PrepLine;

pub fn write_binary(path: &Path, code: &[u8]) -> Result<(), String> {
    std::fs::write(path, code)
        .map_err(|e| format!("[Error] Cannot write binary file {}: {}", path.display(), e))
}

pub fn write_verilog_hex(path: &Path, code: &[u8]) -> Result<(), String> {
    let mut out = String::new();
    for byte in code {
        out.push_str(&format!("{:02X}\n", byte));
    }
    std::fs::write(path, out)
        .map_err(|e| format!("[Error] Cannot write HEX file {}: {}", path.display(), e))
}

pub fn write_intel_hex(path: &Path, code: &[u8]) -> Result<(), String> {
    let mut out = String::new();
    let mut address: u16 = 0;

    for chunk in code.chunks(16) {
        let data_len = chunk.len() as u8;
        let addr_hi = (address >> 8) as u8;
        let addr_lo = (address & 0xFF) as u8;

        let mut checksum: u32 = data_len as u32 + addr_hi as u32 + addr_lo as u32;
        for b in chunk {
            checksum += *b as u32;
        }
        checksum = (!checksum + 1) & 0xFF;

        out.push_str(&format!(":{:02X}{:04X}00", data_len, address));
        for b in chunk {
            out.push_str(&format!("{:02X}", b));
        }
        out.push_str(&format!("{:02X}\n", checksum));

        address = address.wrapping_add(chunk.len() as u16);
    }

    out.push_str(":00000001FF\n");

    std::fs::write(path, out)
        .map_err(|e| format!("[Error] Cannot write Intel HEX file {}: {}", path.display(), e))
}

pub fn write_list(
    path: &Path,
    lines: &[PrepLine],
    adr_list: &AddrList,
    ls: &LinkState,
) -> Result<(), String> {
    let bitstream = adrlist_to_bitstream(adr_list, 0xFF);

    let mut out = String::new();
    out.push_str("HCX Assemble Results\n");
    out.push_str(&"=".repeat(50));
    out.push_str("\n\n");

    out.push_str("Labels and Symbols:\n");
    let mut labels: Vec<(&String, &usize)> = ls.labels.iter().collect();
    labels.sort_by_key(|(_, &addr)| addr);
    for (label, address) in &labels {
        out.push_str(&format!("{}: {:04X}\n", label, address));
    }

    out.push_str("\nline  address  machine code  source code\n");
    out.push_str(&"-".repeat(50));
    out.push('\n');

    use crate::assembler::is_instruction;

    for (_source_line, line_num, unprocessed_line, address_src) in lines {
        let first_tok = unprocessed_line
            .split_whitespace()
            .next()
            .unwrap_or("")
            .to_uppercase();
        let is_inst = is_instruction(&first_tok);

        if let Some((byte_val, lno)) = adr_list.get(address_src) {
            if *lno == *line_num && !unprocessed_line.is_empty() && is_inst {
                out.push_str(&format!(
                    "{:4}  {:04X}     {:02X}            {}\n",
                    line_num, address_src, byte_val, unprocessed_line
                ));
                continue;
            }
        }
        out.push_str(&format!(
            "{:4}  {:04X}                   {}\n",
            line_num, address_src, unprocessed_line
        ));
    }

    out.push('\n');
    out.push_str(&"-".repeat(50));
    out.push('\n');
    out.push_str(&format!(
        "Generated machine code: {} bytes\n\n",
        bitstream.len()
    ));

    out.push_str("Hex dump:\n");
    for (i, chunk) in bitstream.chunks(16).enumerate() {
        let hex_str: String = chunk
            .iter()
            .map(|b| format!("{:02X}", b))
            .collect::<Vec<_>>()
            .join(" ");
        out.push_str(&format!("{:04X}: {:<47}\n", i * 16, hex_str));
    }

    std::fs::write(path, out)
        .map_err(|e| format!("[Error] Cannot write list file {}: {}", path.display(), e))
}
