use std::collections::HashMap;

#[derive(Debug, Clone, PartialEq)]
pub enum InstType {
    Inherent,
    Register,
    Memory,
    Immediate,
    Jump,
}

fn inst_dict(arch: &str) -> Option<HashMap<&'static str, u8>> {
    match arch {
        "HC4" => Some(HashMap::from([
            ("SM", 0x00), ("SC", 0x10), ("SU", 0x20), ("AD", 0x30),
            ("XR", 0x40), ("OR", 0x50), ("AN", 0x60), ("SA", 0x70),
            ("LM", 0x80), ("LD", 0x90), ("LI", 0xA0),
            ("JP", 0xE0), ("NP", 0xE1),
        ])),
        "HC4E" => Some(HashMap::from([
            ("AD", 0x30),
            ("XR", 0x40), ("SA", 0x70),
            ("LD", 0x90), ("LI", 0xA0),
            ("JP", 0xE0), ("NP", 0xE1),
        ])),
        "HC4XR" => Some(HashMap::from([
            ("SM", 0x00),  ("SC", 0x10), ("SU", 0x20),  ("AD", 0x30),
            ("XR", 0x40),  ("OR", 0x50), ("AN", 0x60),  ("SA", 0x70),
            ("LMA", 0x80), ("LM", 0x90), ("LDA", 0xA0), ("LD", 0xB0),
            ("RCR", 0xC0), ("LI", 0xD0), ("JP", 0xE0),  ("JS", 0xF0), 
                                         ("NP", 0xE1),
        ])),
        _ => None,
    }
}

pub fn inst_type(mnemonic: &str) -> Option<InstType> {
    match mnemonic {
        "RCR" | "NP" => Some(InstType::Inherent),
        "SC" | "SU" | "AD" | "XR" | "OR" | "AN" | "SA" | "LDA" | "LD" => Some(InstType::Register),
        "SM" | "LMA" | "LM" => Some(InstType::Memory),
        "LI" => Some(InstType::Immediate),
        "JP" | "JS" => Some(InstType::Jump),
        _ => None,
    }
}

pub fn is_instruction(mnemonic: &str) -> bool {
    inst_type(mnemonic).is_some()
}

/// Maps address -> (opcode byte, source line number)
pub type AddrList = HashMap<usize, (u8, usize)>;

#[derive(Debug, Default)]
pub struct LinkState {
    /// label name (uppercase) -> address
    pub labels: HashMap<String, usize>,
    /// address -> "LABEL:nibble" string (unresolved LI immediates)
    pub unresolved: HashMap<usize, String>,
}

impl LinkState {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn add_label(&mut self, label: &str, address: usize) -> Result<(), String> {
        let key = label.to_uppercase();
        if self.labels.contains_key(&key) {
            return Err(format!("[Error] Duplicate label definition: {}", label));
        }
        self.labels.insert(key, address);
        Ok(())
    }

    pub fn add_unresolved(&mut self, label: &str, address: usize) {
        self.unresolved.insert(address, label.to_string());
    }

    /// Parse "LABEL:N" and return nibble N of label's address, or None if unresolved.
    pub fn parse_label(&self, label_ref: &str) -> Option<u8> {
        let parts: Vec<&str> = label_ref.splitn(2, ':').collect();
        let label = parts[0].to_uppercase();
        let nibble: u32 = parts.get(1)?.parse().ok()?;
        let addr = self.labels.get(&label)?;
        Some(((addr >> (nibble * 4)) & 0x0F) as u8)
    }
}

/// Highest address code can be placed at (Intel HEX records use 16-bit addresses).
const MAX_ADDRESS: usize = 0xFFFF;

pub fn is_org(token: &str) -> bool {
    matches!(token.to_uppercase().as_str(), ".ORG" | ".ORGANIZE")
}

/// Parse the operands of .ORG and return the new address.
/// Shared with the preprocessor so that both address counters stay in sync.
pub fn parse_org(operands: &[&str], lineno: usize) -> Result<usize, String> {
    match strip_slash_comment(operands) {
        [operand] => {
            let address = parse_number(operand)
                .ok_or_else(|| format!("[Error] Invalid .ORG address: {} in line {}", operand, lineno))?;
            if address > MAX_ADDRESS {
                return Err(format!(
                    "[Error] Too big .ORG address: {} in line {} (max: 0x{:04X})",
                    operand, lineno, MAX_ADDRESS
                ));
            }
            Ok(address)
        }
        _ => Err(format!(
            "[Error] Invalid .ORG directive in line {} (expected: .ORG ADDRESS)",
            lineno
        )),
    }
}

/// Parse the operands of .EQU and return (name, value).
fn parse_equ<'a>(operands: &[&'a str], lineno: usize) -> Result<(&'a str, usize), String> {
    match strip_slash_comment(operands) {
        [name, _] if name.contains(':') => {
            Err(format!("[Error] Invalid .EQU name: {} in line {}", name, lineno))
        }
        [name, value] => parse_number(value)
            .map(|v| (*name, v))
            .ok_or_else(|| format!("[Error] Invalid .EQU value: {} in line {}", value, lineno)),
        _ => Err(format!(
            "[Error] Invalid .EQU directive in line {} (expected: .EQU NAME VALUE)",
            lineno
        )),
    }
}

/// Drop a trailing `// comment` from an operand list.
fn strip_slash_comment<'t, 'a>(operands: &'t [&'a str]) -> &'t [&'a str] {
    let end = operands
        .iter()
        .position(|t| t.starts_with("//"))
        .unwrap_or(operands.len());
    &operands[..end]
}

/// Place one byte at `address` and advance it, rejecting overlaps and out-of-range addresses.
fn place(
    machine_code: &mut AddrList,
    address: &mut usize,
    byte: u8,
    lineno: usize,
) -> Result<(), String> {
    if *address > MAX_ADDRESS {
        return Err(format!(
            "[Error] Address 0x{:X} in line {} exceeds 0x{:04X}",
            address, lineno, MAX_ADDRESS
        ));
    }
    if let Some((_, prev)) = machine_code.get(address) {
        return Err(format!(
            "[Error] Address 0x{:04X} in line {} is already used by line {}",
            address, lineno, prev
        ));
    }
    machine_code.insert(*address, (byte, lineno));
    *address += 1;
    Ok(())
}

/// Assemble preprocessed lines into machine code.
/// Input: slice of (processed_line, lineno)
/// Output: AddrList mapping address -> (opcode, lineno)
pub fn assemble(
    code: &[(String, usize)],
    ls: &mut LinkState,
    arch: &str,
) -> Result<AddrList, String> {
    let inst_dict = inst_dict(arch)
        .ok_or_else(|| format!("[Error] Unsupported architecture: {}", arch))?;

    let jmp_conds: HashMap<&str, u8> = HashMap::from([
        ("C", 0x02), ("NC", 0x03), ("Z", 0x04), ("NZ", 0x05),
    ]);

    let mut machine_code: AddrList = HashMap::new();
    let mut address: usize = 0;

    for (line, lineno) in code {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }

        let mut tokens: Vec<&str> = trimmed.split_whitespace().collect();

        // Label on same line as instruction
        if tokens[0].ends_with(':') {
            let label = &tokens[0][..tokens[0].len() - 1];
            ls.add_label(label, address)?;
            tokens.remove(0);
            if tokens.is_empty() {
                continue;
            }
        }

        let mnemonic = tokens[0].to_uppercase();

        if mnemonic == ".EQU" {
            let (name, value) = parse_equ(&tokens[1..], *lineno)?;
            ls.add_label(name, value)
                .map_err(|e| format!("{} in line {}", e, lineno))?;
            continue;
        }
        if is_org(&mnemonic) {
            address = parse_org(&tokens[1..], *lineno)?;
            continue;
        }

        let opcode = inst_dict
            .get(mnemonic.as_str())
            .copied()
            .ok_or_else(|| format!("[Error] Invalid instruction: {} in line {}", tokens[0], lineno))?;

        match inst_type(&mnemonic) {
            None => {
                return Err(format!(
                    "[Error] Oops! {} is in inst_dict but not inst_types",
                    mnemonic
                ))
            }
            Some(InstType::Inherent) => {
                place(&mut machine_code, &mut address, opcode, *lineno)?;
            }
            Some(InstType::Register) => {
                let operand_str = tokens.get(1).ok_or_else(|| {
                    format!("[Error] Missing operand for {} in line {}", mnemonic, lineno)
                })?;
                let reg_num = parse_register(operand_str)
                    .ok_or_else(|| format!("[Error] Invalid register: {} in line {}", operand_str, lineno))?;
                if reg_num > 15 {
                    return Err(format!(
                        "Too big register designator: {} in line {}",
                        reg_num, lineno
                    ));
                }
                place(&mut machine_code, &mut address, opcode + reg_num, *lineno)?;
            }
            Some(InstType::Memory) => {
                let page = match tokens.get(1) {
                    None => 0,
                    Some(operand_str) => parse_memory_page(operand_str).ok_or_else(|| {
                        format!("[Error] Invalid memory page: {} in line {}", operand_str, lineno)
                    })?,
                };
                if page > 15 {
                    return Err(format!(
                        "Too big memory page: {} in line {}",
                        page, lineno
                    ));
                }
                place(&mut machine_code, &mut address, opcode + page, *lineno)?;
            }
            Some(InstType::Immediate) => {
                let operand_str = tokens.get(1).ok_or_else(|| {
                    format!("[Error] Missing operand for LI in line {}", lineno)
                })?;
                // Label reference: #LABEL:N
                if let Some(label_ref) = operand_str.strip_prefix('#') {
                    if label_ref.contains(':') && !label_ref.starts_with("0x") && !label_ref.starts_with("0b") {
                        ls.add_unresolved(label_ref, address);
                        place(&mut machine_code, &mut address, opcode, *lineno)?;
                        continue;
                    }
                    // Numeric immediate
                    let val = parse_immediate(label_ref).ok_or_else(|| {
                        format!("Invalid immediate value: {} in line {}", operand_str, lineno)
                    })?;
                    if val > 15 {
                        return Err(format!(
                            "Too big immediate value: {} in line {}",
                            val, lineno
                        ));
                    }
                    place(&mut machine_code, &mut address, opcode + val, *lineno)?;
                } else {
                    return Err(format!(
                        "Invalid immediate format: {} in line {}",
                        operand_str, lineno
                    ));
                }
            }
            Some(InstType::Jump) => {
                if tokens.len() == 1 {
                    place(&mut machine_code, &mut address, opcode, *lineno)?;
                } else {
                    let flag = tokens[1].to_uppercase();
                    let flag_val = jmp_conds.get(flag.as_str()).copied().ok_or_else(|| {
                        format!("Invalid jump flag: {} in line {}", flag, lineno)
                    })?;
                    place(&mut machine_code, &mut address, opcode + flag_val, *lineno)?;
                }
            }
        }
    }

    // Resolve unresolved label references
    let unresolved: Vec<(usize, String)> = ls
        .unresolved
        .iter()
        .map(|(addr, label)| (*addr, label.clone()))
        .collect();

    for (addr, label_ref) in unresolved {
        let nibble = ls
            .parse_label(&label_ref)
            .ok_or_else(|| format!("[Error] Undefined label: {}", label_ref))?;
        let entry = machine_code
            .get_mut(&addr)
            .ok_or_else(|| format!("[Error] Address {} not found during resolution", addr))?;
        entry.0 += nibble;
    }

    Ok(machine_code)
}

fn parse_register(s: &str) -> Option<u8> {
    let lower = s.to_lowercase();
    let stripped = lower.strip_prefix('r')?;
    stripped.parse().ok()
}

fn parse_memory_page(s: &str) -> Option<u8> {
    let lower = s.to_lowercase();
    let stripped = lower.strip_prefix('p')?;
    stripped.parse().ok()
}

fn parse_immediate(s: &str) -> Option<u8> {
    parse_number(s)?.try_into().ok()
}

/// Parse a decimal, 0x or 0b number.
fn parse_number(s: &str) -> Option<usize> {
    if let Some(hex) = s.strip_prefix("0x").or_else(|| s.strip_prefix("0X")) {
        usize::from_str_radix(hex, 16).ok()
    } else if let Some(bin) = s.strip_prefix("0b").or_else(|| s.strip_prefix("0B")) {
        usize::from_str_radix(bin, 2).ok()
    } else {
        s.parse().ok()
    }
}

/// Convert AddrList to a flat byte vector, filling gaps with `filler`.
pub fn adrlist_to_bitstream(adrlist: &AddrList, filler: u8) -> Vec<u8> {
    if adrlist.is_empty() {
        return vec![];
    }
    let max_addr = *adrlist.keys().max().unwrap();
    let mut bitstream = vec![filler; max_addr + 1];
    for (addr, (code, _)) in adrlist {
        bitstream[*addr] = *code;
    }
    bitstream
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make_code(lines: &[(&str, usize)]) -> Vec<(String, usize)> {
        lines.iter().map(|(s, n)| (s.to_string(), *n)).collect()
    }

    #[test]
    fn test_basic_instructions() {
        let code = make_code(&[
            ("SM", 1), ("SC r10", 2), ("SU r15", 3),
            ("LI #5", 4), ("JP NC", 5), ("JP", 6),
        ]);
        let mut ls = LinkState::new();
        let result = assemble(&code, &mut ls, "HC4").unwrap();
        assert_eq!(result[&0], (0x00, 1));
        assert_eq!(result[&1], (0x1A, 2));
        assert_eq!(result[&2], (0x2F, 3));
        assert_eq!(result[&3], (0xA5, 4));
        assert_eq!(result[&4], (0xE3, 5));
        assert_eq!(result[&5], (0xE0, 6));
    }

    #[test]
    fn test_label_and_np() {
        let code = make_code(&[
            ("NP", 1),
            ("LOOP: SM", 2),
            ("SC r12", 3),
            ("SU r0", 4),
            ("LI #LOOP:0", 5),
            ("LI #LOOP:1", 6),
            ("JP Z", 7),
            ("JP", 8),
        ]);
        let mut ls = LinkState::new();
        let result = assemble(&code, &mut ls, "HC4").unwrap();
        assert_eq!(result[&0], (0xE1, 1));
        assert_eq!(result[&1], (0x00, 2));
        assert_eq!(result[&2], (0x1C, 3));
        assert_eq!(result[&3], (0x20, 4));
        assert_eq!(result[&4], (0xA1, 5)); // LOOP is at addr 1, nibble 0 = 1
        assert_eq!(result[&5], (0xA0, 6)); // nibble 1 = 0
        assert_eq!(result[&6], (0xE4, 7));
        assert_eq!(result[&7], (0xE0, 8));
    }

    #[test]
    fn test_invalid_instruction() {
        let code = make_code(&[("XX r1", 1)]);
        let mut ls = LinkState::new();
        assert!(assemble(&code, &mut ls, "HC4").is_err());
    }

    #[test]
    fn test_register_too_large() {
        let code = make_code(&[("SC r16", 1)]);
        let mut ls = LinkState::new();
        assert!(assemble(&code, &mut ls, "HC4").is_err());
    }

    #[test]
    fn test_immediate_too_large() {
        let code = make_code(&[("LI #16", 1)]);
        let mut ls = LinkState::new();
        assert!(assemble(&code, &mut ls, "HC4").is_err());
    }

    #[test]
    fn test_adrlist_to_bitstream() {
        let mut adrlist = AddrList::new();
        adrlist.insert(0, (0xAB, 1));
        adrlist.insert(2, (0xCD, 2));
        let bs = adrlist_to_bitstream(&adrlist, 0xFF);
        assert_eq!(bs, vec![0xAB, 0xFF, 0xCD]);
    }

    #[test]
    fn test_hc4e_arch() {
        let code = make_code(&[("AD r3", 1), ("LI #5", 2)]);
        let mut ls = LinkState::new();
        let result = assemble(&code, &mut ls, "HC4E").unwrap();
        assert_eq!(result[&0], (0x33, 1));
        assert_eq!(result[&1], (0xA5, 2));
    }

    #[test]
    fn test_unsupported_arch() {
        let code = make_code(&[("NP", 1)]);
        let mut ls = LinkState::new();
        assert!(assemble(&code, &mut ls, "HC8").is_err());
    }

    #[test]
    fn test_hc4xr_arch() {
        let code = make_code(&[
            ("START:", 1),
            ("SM p1", 2), ("SC r2", 3), ("SU r3", 4), ("AD r4", 5),
            ("XR r5", 6), ("OR r6", 7), ("AN r7", 8), ("SA r8", 9),
            ("LMA p3", 10), ("LM p4", 11), ("LDA r9", 12), ("LD r10", 13),
            ("RCR", 14), ("LI #START:0", 15), ("LI #0xF", 16),
            ("JP NZ", 17), ("NP", 18),
        ]);
        let mut ls = LinkState::new();
        let result = assemble(&code, &mut ls, "HC4XR").unwrap();
        assert_eq!(result[&0x00], (0x01, 2));
        assert_eq!(result[&0x01], (0x12, 3));
        assert_eq!(result[&0x02], (0x23, 4));
        assert_eq!(result[&0x03], (0x34, 5));
        assert_eq!(result[&0x04], (0x45, 6));
        assert_eq!(result[&0x05], (0x56, 7));
        assert_eq!(result[&0x06], (0x67, 8));
        assert_eq!(result[&0x07], (0x78, 9));
        assert_eq!(result[&0x08], (0x83, 10));
        assert_eq!(result[&0x09], (0x94, 11));
        assert_eq!(result[&0x0A], (0xA9, 12));
        assert_eq!(result[&0x0B], (0xBA, 13));
        assert_eq!(result[&0x0C], (0xC0, 14));
        assert_eq!(result[&0x0D], (0xD0, 15));
        assert_eq!(result[&0x0E], (0xDF, 16));
        assert_eq!(result[&0x0F], (0xE5, 17));
        assert_eq!(result[&0x10], (0xE1, 18));
    }

    #[test]
    fn test_hc4xr_js() {
        let code = make_code(&[("JS", 1), ("JS NC", 2)]);
        let mut ls = LinkState::new();
        let result = assemble(&code, &mut ls, "HC4XR").unwrap();
        assert_eq!(result[&0], (0xF0, 1));
        assert_eq!(result[&1], (0xF3, 2));
    }

    #[test]
    fn test_memory_page_omitted_defaults_to_zero() {
        let code = make_code(&[("SM", 1), ("LMA", 2), ("LM", 3)]);
        let mut ls = LinkState::new();
        let result = assemble(&code, &mut ls, "HC4XR").unwrap();
        assert_eq!(result[&0], (0x00, 1));
        assert_eq!(result[&1], (0x80, 2));
        assert_eq!(result[&2], (0x90, 3));
    }

    #[test]
    fn test_memory_page_invalid() {
        for operand in ["SM foo", "LM r1", "LMA p", "LM p-1"] {
            let code = make_code(&[(operand, 1)]);
            let mut ls = LinkState::new();
            assert!(assemble(&code, &mut ls, "HC4XR").is_err(), "{} should fail", operand);
        }
    }

    #[test]
    fn test_memory_page_too_large() {
        let code = make_code(&[("LM p16", 1)]);
        let mut ls = LinkState::new();
        assert!(assemble(&code, &mut ls, "HC4XR").is_err());
    }

    #[test]
    fn test_duplicate_label() {
        let code = make_code(&[("FOO: SM", 1), ("FOO: SM", 2)]);
        let mut ls = LinkState::new();
        assert!(assemble(&code, &mut ls, "HC4").is_err());
    }

    fn asm(lines: &[(&str, usize)]) -> Result<AddrList, String> {
        assemble(&make_code(lines), &mut LinkState::new(), "HC4")
    }

    #[test]
    fn test_equ_is_label() {
        // Forward reference and case-insensitive, like ordinary labels
        let result = asm(&[
            ("LI #port:0", 1), ("LI #PORT:1", 2), ("LI #PORT:2", 3),
            (".EQU PORT 0x1A5 // comment", 4), ("NP", 5),
        ]).unwrap();
        assert_eq!(result[&0], (0xA5, 1));
        assert_eq!(result[&1], (0xAA, 2));
        assert_eq!(result[&2], (0xA1, 3));
        assert_eq!(result[&3], (0xE1, 5));
    }

    #[test]
    fn test_equ_errors() {
        assert!(asm(&[(".EQU N 5", 1), ("LI #N", 2)]).is_err());
        assert!(asm(&[(".EQU N 5", 1), (".EQU n 6", 2)]).is_err());
        assert!(asm(&[(".EQU N 5", 1), ("N: NP", 2)]).is_err());
        for line in [".EQU", ".EQU N", ".EQU N 1 2", ".EQU N foo", ".EQU N: 1"] {
            assert!(asm(&[(line, 1)]).is_err(), "{} should fail", line);
        }
    }

    #[test]
    fn test_org() {
        let result = asm(&[
            ("NP", 1), (".ORG 0x12", 2), ("FOO: LI #FOO:0", 3), ("LI #FOO:1", 4),
            (".organize 4", 5), ("BAR:", 6), ("LI #BAR:0", 7),
        ]).unwrap();
        assert_eq!(result.len(), 4);
        assert_eq!(result[&0], (0xE1, 1));
        assert_eq!(result[&0x12], (0xA2, 3));
        assert_eq!(result[&0x13], (0xA1, 4));
        assert_eq!(result[&4], (0xA4, 7));
    }

    #[test]
    fn test_org_errors() {
        assert!(asm(&[("NP", 1), ("NP", 2), (".ORG 1", 3), ("NP", 4)]).is_err());
        assert!(asm(&[(".ORG 0xFFFF", 1), ("NP", 2)]).is_ok());
        assert!(asm(&[(".ORG 0xFFFF", 1), ("NP", 2), ("NP", 3)]).is_err());
        for line in [".ORG", ".ORG 1 2", ".ORG foo", ".ORG 0x10000"] {
            assert!(asm(&[(line, 1)]).is_err(), "{} should fail", line);
        }
    }
}
