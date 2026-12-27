use std::collections::HashMap;
use std::path::{Path, PathBuf};

use crate::assembler::{is_instruction, is_org, parse_org};

/// Scoped define store.
#[derive(Debug, Clone)]
pub struct Defines {
    scopes: Vec<HashMap<String, String>>,
}

impl Defines {
    pub fn new() -> Self {
        Self { scopes: vec![HashMap::new()] }
    }

    pub fn add(&mut self, key: &str, value: &str) -> Result<(), String> {
        let top = self.scopes.last_mut().unwrap();
        if top.contains_key(key) {
            return Err(format!("[Error] Duplicate define: {}", key));
        }
        top.insert(key.to_string(), value.to_string());
        Ok(())
    }

    pub fn get(&self, key: &str) -> Option<&str> {
        for scope in self.scopes.iter().rev() {
            if let Some(v) = scope.get(key) {
                return Some(v.as_str());
            }
        }
        None
    }

    pub fn push_scope(&mut self) {
        self.scopes.push(HashMap::new());
    }

    pub fn pop_scope(&mut self) -> Result<(), String> {
        if self.scopes.len() <= 1 {
            return Err("[Error] No scope to end.".to_string());
        }
        self.scopes.pop();
        Ok(())
    }

    /// Iterate all visible (key, value) pairs (inner scopes shadow outer).
    pub fn iter_visible(&self) -> impl Iterator<Item = (&str, &str)> {
        let mut seen = std::collections::HashSet::new();
        let mut pairs = Vec::new();
        for scope in self.scopes.iter().rev() {
            for (k, v) in scope {
                if seen.insert(k.as_str()) {
                    pairs.push((k.as_str(), v.as_str()));
                }
            }
        }
        pairs.into_iter()
    }
}

impl Default for Defines {
    fn default() -> Self { Self::new() }
}

/// Macro store: name -> (lines, params)
#[derive(Debug, Clone, Default)]
pub struct Macros {
    macros: HashMap<String, (Vec<String>, Vec<String>)>,
}

impl Macros {
    pub fn new() -> Self { Self::default() }

    pub fn add(&mut self, name: &str, lines: Vec<String>, params: Vec<String>) -> Result<(), String> {
        let key = name.to_uppercase();
        if self.macros.contains_key(&key) {
            return Err(format!("[Error] Duplicate macro definition: {}", name));
        }
        self.macros.insert(key, (lines, params));
        Ok(())
    }

    pub fn get(&self, name: &str) -> Option<&(Vec<String>, Vec<String>)> {
        self.macros.get(&name.to_uppercase())
    }
}

/// One preprocessed line: (processed_line, lineno, original_line, address_at_that_point)
pub type PrepLine = (String, usize, String, usize);

/// Preprocess assembly source lines.
///
/// - `lines`: raw source lines
/// - `child`: true when called recursively (for macro expansion or include)
/// - `lineno_start`: line number offset for child calls
/// - `include_paths`: directories to search for .INCLUDE files
/// - `defines`, `macros`: mutable shared state
/// - `address`: current program counter (mutable reference for correct tracking)
pub fn preprocess(
    lines: &[String],
    child: bool,
    lineno_start: usize,
    include_paths: &[PathBuf],
    defines: &mut Defines,
    macros: &mut Macros,
    address: &mut usize,
) -> Result<Vec<PrepLine>, String> {
    let mut processed: Vec<PrepLine> = Vec::new();
    let mut i = 0;

    while i < lines.len() {
        let raw_line = &lines[i];
        i += 1;

        let lineno = if child { lineno_start + i - 1 } else { i };

        let unprocessed_line = raw_line.trim().to_string();

        // Strip comment
        let line = strip_comment(raw_line.trim());
        let tokens: Vec<&str> = line.split_whitespace().collect();

        if tokens.is_empty() {
            processed.push((String::new(), lineno, unprocessed_line, *address));
            continue;
        }

        let directive_key = tokens[0].to_uppercase();

        // .DEF / .DEFINE
        if directive_key == ".DEF" || directive_key == ".DEFINE" {
            if tokens.len() < 3 {
                return Err(format!(
                    "[Error] Invalid .DEF or .DEFINE directive at line {}",
                    lineno
                ));
            }
            defines.add(tokens[1], &tokens[2..].join(" "))?;
            processed.push((String::new(), lineno, unprocessed_line, *address));
            continue;
        }

        // .MACRO
        if directive_key == ".MACRO" {
            if child {
                return Err(format!(
                    "[Error] Nested macros are not supported (line {})",
                    lineno
                ));
            }
            if tokens.len() < 2 {
                return Err(format!("[Error] Invalid .MACRO directive at line {}", lineno));
            }
            let macro_name = tokens[1];
            let params: Vec<String> = tokens[2..].iter().map(|s| s.to_string()).collect();
            let mut macro_lines: Vec<String> = Vec::new();
            processed.push((String::new(), lineno, unprocessed_line.clone(), *address));

            let mut found_end = false;
            while i < lines.len() {
                let ml = lines[i].trim().to_string();
                let ml_clean = strip_comment(&ml).to_uppercase();
                macro_lines.push(lines[i].clone());
                processed.push((String::new(), lineno + macro_lines.len(), ml.clone(), *address));
                i += 1;
                if ml_clean.starts_with(".ENDMACRO") || ml_clean.starts_with(".ENDM") {
                    found_end = true;
                    break;
                }
            }
            if !found_end {
                return Err(format!(
                    "[Error] Missing .ENDMACRO directive for macro {}",
                    macro_name
                ));
            }
            macros.add(macro_name, macro_lines, params)?;
            continue;
        }

        // .ENDMACRO / .ENDM inside child (macro body)
        if child && (directive_key == ".ENDMACRO" || directive_key == ".ENDM") {
            return Ok(processed);
        }

        // .INCLUDE / .INC
        if directive_key == ".INCLUDE" || directive_key == ".INC" {
            if tokens.len() < 2 {
                return Err(format!(
                    "[Error] Invalid .INCLUDE directive at line {}",
                    lineno
                ));
            }
            let filename = tokens[1].trim_matches('"');
            processed.push((String::new(), lineno, line.to_string(), *address));

            let resolved = resolve_include(filename, include_paths).ok_or_else(|| {
                format!(
                    "[Error] Included file not found: {} (line {})",
                    filename, lineno
                )
            })?;
            let content = std::fs::read_to_string(&resolved)
                .map_err(|e| format!("[Error] Cannot read include file {}: {}", resolved.display(), e))?;
            let include_lines: Vec<String> = content.lines().map(|l| l.to_string()).collect();
            let sub = preprocess(&include_lines, child, 0, include_paths, defines, macros, address)?;
            processed.extend(sub);
            continue;
        }

        // Apply defines (whole-word substitution)
        let mut subst_line = line.replace('\t', " ");
        // Collect defines first to avoid borrow issues
        let defs: Vec<(String, String)> = defines
            .iter_visible()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect();
        for (key, val) in &defs {
            subst_line = replace_whole_word(&subst_line, key, val);
        }

        let subst_tokens: Vec<&str> = subst_line.split_whitespace().collect();
        let first_tok = subst_tokens.first().copied().unwrap_or("").to_uppercase();

        // Macro invocation
        if !child && macros.get(&first_tok).is_some() {
            let macro_args: Vec<String> = subst_tokens[1..].iter().map(|s| s.to_string()).collect();
            let (macro_lines, params) = macros.get(&first_tok).unwrap().clone();

            if macro_args.len() != params.len() {
                return Err(format!(
                    "[Error] Macro {} expects {} arguments, got {} (line {})",
                    first_tok,
                    params.len(),
                    macro_args.len(),
                    lineno
                ));
            }

            processed.push((String::new(), lineno, format!("; {} [MACRO]", unprocessed_line), *address));

            defines.push_scope();
            for (param, arg) in params.iter().zip(macro_args.iter()) {
                defines.add(param, arg)?;
            }
            let expanded = preprocess(&macro_lines, true, lineno, include_paths, defines, macros, address)?;
            processed.extend(expanded);
            defines.pop_scope()?;
            continue;
        }

        // .ORG (optionally after a label): keep the address in sync with assemble()
        let statement = match subst_tokens.first() {
            Some(tok) if tok.ends_with(':') => &subst_tokens[1..],
            _ => &subst_tokens[..],
        };
        if let Some((directive, operands)) = statement.split_first() {
            if is_org(directive) {
                *address = parse_org(operands, lineno)?;
            }
        }

        processed.push((subst_line.clone(), lineno, unprocessed_line, *address));

        // Advance address if this is an instruction
        if !first_tok.is_empty() && !first_tok.ends_with(':') {
            if is_instruction(&first_tok) {
                *address += 1;
            } else {
                // Could be "LABEL: INST" pattern (with space after colon)
                // subst_line already has the label removed by assemble(), so just check remaining
                let remaining: Vec<&str> = subst_line.split_whitespace().collect();
                if remaining.len() >= 2 && remaining[0].ends_with(':') {
                    let maybe_inst = remaining[1].to_uppercase();
                    if is_instruction(&maybe_inst) {
                        *address += 1;
                    }
                }
            }
        } else if first_tok.ends_with(':') {
            // Label-only or label + instruction on same line
            let rest_tokens: Vec<&str> = subst_tokens[1..].iter().copied().collect();
            if let Some(inst) = rest_tokens.first() {
                if is_instruction(&inst.to_uppercase()) {
                    *address += 1;
                }
            }
        }
    }

    Ok(processed)
}

fn strip_comment(line: &str) -> &str {
    if let Some(idx) = line.find(';') {
        &line[..idx]
    } else {
        line
    }
}

fn replace_whole_word(text: &str, word: &str, replacement: &str) -> String {
    // Simple whole-word replacement using character boundary checks
    let mut result = String::new();
    let mut remaining = text;
    while let Some(pos) = remaining.find(word) {
        let before = &remaining[..pos];
        let after = &remaining[pos + word.len()..];

        let left_ok = before
            .chars()
            .last()
            .map(|c| !c.is_alphanumeric() && c != '_')
            .unwrap_or(true);
        let right_ok = after
            .chars()
            .next()
            .map(|c| !c.is_alphanumeric() && c != '_')
            .unwrap_or(true);

        if left_ok && right_ok {
            result.push_str(before);
            result.push_str(replacement);
        } else {
            result.push_str(before);
            result.push_str(word);
        }
        remaining = after;
    }
    result.push_str(remaining);
    result
}

fn resolve_include(filename: &str, include_paths: &[PathBuf]) -> Option<PathBuf> {
    for dir in include_paths {
        let candidate = dir.join(filename);
        if candidate.exists() {
            return Some(candidate);
        }
    }
    // Try as absolute/relative path
    let p = Path::new(filename);
    if p.exists() {
        return Some(p.to_path_buf());
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lines(s: &str) -> Vec<String> {
        s.lines().map(|l| l.to_string()).collect()
    }

    fn prep(src: &str) -> Result<Vec<PrepLine>, String> {
        let mut d = Defines::new();
        let mut m = Macros::new();
        let mut addr = 0usize;
        preprocess(&lines(src), false, 0, &[], &mut d, &mut m, &mut addr)
    }

    #[test]
    fn test_comment_stripped() {
        let result = prep("; This is a comment line\nLD r0\nLI #0\nJP").unwrap();
        let code: Vec<&str> = result.iter().map(|(l, ..)| l.as_str()).collect();
        assert!(code.contains(&"LD r0"));
        assert!(code.contains(&"LI #0"));
        assert!(code.contains(&"JP"));
    }

    #[test]
    fn test_define_substitution() {
        let result = prep(".DEF REG1 r1\n.DEF REG2 r2\nXR REG1\nOR REG2\nAN r3\nSA r4").unwrap();
        let code: Vec<&str> = result.iter().filter(|(l, ..)| !l.is_empty()).map(|(l, ..)| l.as_str()).collect();
        assert!(code.iter().any(|l| l.contains("XR r1")));
        assert!(code.iter().any(|l| l.contains("OR r2")));
    }

    #[test]
    fn test_macro_expansion() {
        let src = ".MACRO ADD_REGS REG_A REG_B\nLD REG_A\nLD REG_B\nAD REG_A\n.ENDM\nADD_REGS r1 r2\nJP";
        let result = prep(src).unwrap();
        let code: Vec<&str> = result.iter().filter(|(l, ..)| !l.is_empty()).map(|(l, ..)| l.as_str()).collect();
        assert!(code.iter().any(|l| l.contains("LD r1")));
        assert!(code.iter().any(|l| l.contains("LD r2")));
        assert!(code.iter().any(|l| l.contains("AD r1")));
        assert!(code.iter().any(|l| *l == "JP"));
    }

    #[test]
    fn test_replace_whole_word() {
        assert_eq!(replace_whole_word("LI REG1", "REG1", "r1"), "LI r1");
        assert_eq!(replace_whole_word("LI REG10", "REG1", "r1"), "LI REG10");
        assert_eq!(replace_whole_word("REG1 REG1", "REG1", "r1"), "r1 r1");
    }

    /// Every instruction line must have the same address in preprocess() and assemble().
    fn assert_addresses_match(src: &str) -> crate::assembler::AddrList {
        let prepped = prep(src).unwrap();
        let code: Vec<(String, usize)> = prepped.iter().map(|(l, n, ..)| (l.clone(), *n)).collect();
        let mut ls = crate::assembler::LinkState::new();
        let machine_code = crate::assembler::assemble(&code, &mut ls, "HC4").unwrap();
        let mut from_prep: Vec<(usize, usize)> = prepped
            .iter()
            .filter(|(l, ..)| l.split_whitespace().any(|t| is_instruction(&t.to_uppercase())))
            .map(|(_, n, _, a)| (*a, *n))
            .collect();
        let mut from_asm: Vec<(usize, usize)> =
            machine_code.iter().map(|(a, (_, n))| (*a, *n)).collect();
        from_prep.sort();
        from_asm.sort();
        assert_eq!(from_prep, from_asm);
        machine_code
    }

    #[test]
    fn test_org_addresses_match_assembler() {
        let mc = assert_addresses_match(
            ".DEF BASE 0x20\n.MACRO AT ADDR\n.ORG ADDR\nNP\n.ENDM\nNP\nEND: .ORG BASE\nLI #END:0\nAT 0x30\nJP\n.ORG 0x10\nX: NP",
        );
        let mut addrs: Vec<usize> = mc.keys().copied().collect();
        addrs.sort();
        assert_eq!(addrs, vec![0, 0x10, 0x20, 0x30, 0x31]);
        assert_eq!(mc[&0x20].0, 0xA1); // END is the address before .ORG
    }

    #[test]
    fn test_equ_is_not_substituted() {
        let mc = assert_addresses_match(".DEF V 0x21\n.EQU N V\nLI #N:0\nLI #N:1");
        assert_eq!(mc[&0].0, 0xA1);
        assert_eq!(mc[&1].0, 0xA2);
    }
}
