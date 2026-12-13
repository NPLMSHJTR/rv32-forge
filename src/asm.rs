//! Two-Pass Pure-Rust RV32IM Assembler (Labels, Pseudo-Instructions, `.word`/`.byte`/`.asciz`).

use std::collections::HashMap;

use crate::isa::{encode_b, encode_i, encode_j, encode_r, encode_s, encode_u, ABI_NAMES};

#[derive(Clone, Debug)]
pub struct AsmError {
    pub line: usize,
    pub message: String,
}

impl std::fmt::Display for AsmError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "line {}: {}", self.line, self.message)
    }
}

#[derive(Clone, Debug)]
pub struct AsmOutput {
    pub bytes: Vec<u8>,
    pub labels: HashMap<String, u32>,
}

fn parse_reg(tok: &str, line: usize) -> Result<u32, AsmError> {
    let t = tok.trim().to_ascii_lowercase();
    if t == "fp" {
        return Ok(8);
    }
    if let Some(rest) = t.strip_prefix('x') {
        if let Ok(n) = rest.parse::<u32>() {
            if n < 32 {
                return Ok(n);
            }
        }
    }
    for (idx, &abi) in ABI_NAMES.iter().enumerate() {
        if t == abi {
            return Ok(idx as u32);
        }
    }
    Err(AsmError {
        line,
        message: format!("unknown register `{tok}`"),
    })
}

fn parse_int(tok: &str, line: usize) -> Result<i64, AsmError> {
    let s = tok.trim();
    if let Some(rest) = s.strip_prefix("-0x").or_else(|| s.strip_prefix("-0X")) {
        i64::from_str_radix(rest, 16)
            .map(|v| -v)
            .map_err(|_| AsmError {
                line,
                message: format!("invalid hex literal `{s}`"),
            })
    } else if let Some(rest) = s.strip_prefix("0x").or_else(|| s.strip_prefix("0X")) {
        i64::from_str_radix(rest, 16).map_err(|_| AsmError {
            line,
            message: format!("invalid hex literal `{s}`"),
        })
    } else if let Some(rest) = s.strip_prefix("0b").or_else(|| s.strip_prefix("0B")) {
        i64::from_str_radix(rest, 2).map_err(|_| AsmError {
            line,
            message: format!("invalid binary literal `{s}`"),
        })
    } else {
        s.parse::<i64>().map_err(|_| AsmError {
            line,
            message: format!("invalid integer `{s}`"),
        })
    }
}

fn parse_mem_operand(tok: &str, line: usize) -> Result<(i32, u32), AsmError> {
    let s = tok.trim();
    let Some(open) = s.find('(') else {
        return Err(AsmError {
            line,
            message: format!("expected offset(reg), got `{s}`"),
        });
    };
    let Some(close) = s.rfind(')') else {
        return Err(AsmError {
            line,
            message: format!("missing closing `)` in `{s}`"),
        });
    };
    let off_str = s[..open].trim();
    let reg_str = &s[open + 1..close];
    let offset = if off_str.is_empty() {
        0
    } else {
        parse_int(off_str, line)? as i32
    };
    let reg = parse_reg(reg_str, line)?;
    Ok((offset, reg))
}

fn split_operands(rest: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut in_str = false;
    let mut escape = false;
    for ch in rest.chars() {
        if in_str {
            cur.push(ch);
            if escape {
                escape = false;
            } else if ch == '\\' {
                escape = true;
            } else if ch == '"' {
                in_str = false;
            }
        } else if ch == '"' {
            in_str = true;
            cur.push(ch);
        } else if ch == ',' {
            let trimmed = cur.trim();
            if !trimmed.is_empty() {
                out.push(trimmed.to_string());
            }
            cur.clear();
        } else {
            cur.push(ch);
        }
    }
    let trimmed = cur.trim();
    if !trimmed.is_empty() {
        out.push(trimmed.to_string());
    }
    out
}

fn strip_comment(line: &str) -> &str {
    let bytes = line.as_bytes();
    let mut in_str = false;
    let mut escape = false;
    let mut i = 0;
    while i < bytes.len() {
        let b = bytes[i];
        if in_str {
            if escape {
                escape = false;
            } else if b == b'\\' {
                escape = true;
            } else if b == b'"' {
                in_str = false;
            }
        } else if b == b'"' {
            in_str = true;
        } else if b == b'#' || b == b';' || (b == b'/' && i + 1 < bytes.len() && bytes[i + 1] == b'/')
        {
            return &line[..i];
        }
        i += 1;
    }
    line
}

fn parse_string_literal(tok: &str, line: usize) -> Result<Vec<u8>, AsmError> {
    let s = tok.trim();
    if !(s.starts_with('"') && s.ends_with('"') && s.len() >= 2) {
        return Err(AsmError {
            line,
            message: format!("expected quoted string literal, got `{s}`"),
        });
    }
    let inner = &s[1..s.len() - 1];
    let mut bytes = Vec::new();
    let mut chars = inner.chars();
    while let Some(c) = chars.next() {
        if c == '\\' {
            match chars.next() {
                Some('n') => bytes.push(b'\n'),
                Some('r') => bytes.push(b'\r'),
                Some('t') => bytes.push(b'\t'),
                Some('0') => bytes.push(0),
                Some('\\') => bytes.push(b'\\'),
                Some('"') => bytes.push(b'"'),
                Some(other) => bytes.push(other as u8),
                None => break,
            }
        } else {
            bytes.push(c as u8);
        }
    }
    Ok(bytes)
}

#[derive(Clone)]
struct ParsedLine {
    line_no: usize,
    addr: u32,
    mnemonic: String,
    ops: Vec<String>,
}

fn require_ops(ops: &[String], expected: usize, line: usize, mn: &str) -> Result<(), AsmError> {
    if ops.len() != expected {
        return Err(AsmError {
            line,
            message: format!("`{mn}` expects {expected} operand(s), got {}", ops.len()),
        });
    }
    Ok(())
}

fn resolve_target(tok: &str, labels: &HashMap<String, u32>, line: usize) -> Result<u32, AsmError> {
    if let Some(&addr) = labels.get(tok.trim()) {
        Ok(addr)
    } else {
        parse_int(tok, line).map(|v| v as u32)
    }
}

fn split_hi_lo(val: i32) -> (u32, i32) {
    let u = val as u32;
    let hi = u.wrapping_add(0x800) & 0xFFFF_F000;
    let lo = (u.wrapping_sub(hi)) as i32;
    (hi, lo)
}

/// Assemble RISC-V RV32IM source text into flat little-endian machine code bytes starting at `0x0000`.
pub fn assemble(source: &str) -> Result<AsmOutput, AsmError> {
    let mut labels: HashMap<String, u32> = HashMap::new();
    let mut items: Vec<ParsedLine> = Vec::new();
    let mut cursor: u32 = 0;

    // Pass 1: parse labels and compute exact byte addresses for every instruction & directive
    for (idx, raw_line) in source.lines().enumerate() {
        let line_no = idx + 1;
        let mut s = strip_comment(raw_line).trim();
        while !s.is_empty() {
            // Handle one or more `label:` prefixes
            if let Some(colon) = s.find(':') {
                let candidate = s[..colon].trim();
                let is_label = !candidate.is_empty()
                    && !candidate.contains(' ')
                    && !candidate.contains('\t')
                    && !candidate.starts_with('"');
                if is_label {
                    labels.insert(candidate.to_string(), cursor);
                    s = s[colon + 1..].trim();
                    continue;
                }
            }
            break;
        }
        if s.is_empty() {
            continue;
        }

        let mut parts = s.splitn(2, char::is_whitespace);
        let mn = parts.next().unwrap_or("").to_ascii_lowercase();
        let rest = parts.next().unwrap_or("").trim();
        let ops = if rest.is_empty() {
            Vec::new()
        } else {
            split_operands(rest)
        };

        let size: u32 = match mn.as_str() {
            ".text" | ".data" | ".globl" | ".global" => 0,
            ".align" => {
                require_ops(&ops, 1, line_no, &mn)?;
                let p = parse_int(&ops[0], line_no)? as u32;
                let align = 1u32 << p.min(12);
                let rem = cursor & (align - 1);
                if rem == 0 {
                    0
                } else {
                    align - rem
                }
            }
            ".org" => {
                require_ops(&ops, 1, line_no, &mn)?;
                let target = parse_int(&ops[0], line_no)? as u32;
                if target < cursor {
                    return Err(AsmError {
                        line: line_no,
                        message: format!(".org 0x{target:x} moves backwards past 0x{cursor:x}"),
                    });
                }
                target - cursor
            }
            ".word" => (ops.len() as u32) * 4,
            ".byte" => ops.len() as u32,
            ".space" => {
                require_ops(&ops, 1, line_no, &mn)?;
                parse_int(&ops[0], line_no)?.max(0) as u32
            }
            ".asciz" | ".string" => {
                require_ops(&ops, 1, line_no, &mn)?;
                let bytes = parse_string_literal(&ops[0], line_no)?;
                (bytes.len() as u32) + 1
            }
            ".ascii" => {
                require_ops(&ops, 1, line_no, &mn)?;
                let bytes = parse_string_literal(&ops[0], line_no)?;
                bytes.len() as u32
            }
            "li" => {
                require_ops(&ops, 2, line_no, &mn)?;
                let val = parse_int(&ops[1], line_no)?;
                if (-2048..=2047).contains(&val) {
                    4
                } else {
                    8
                }
            }
            "la" => {
                require_ops(&ops, 2, line_no, &mn)?;
                8
            }
            _ => 4,
        };

        if mn != ".text" && mn != ".data" && mn != ".globl" && mn != ".global" {
            // Ensure instructions are 4-byte aligned
            let is_dir = mn.starts_with('.');
            if !is_dir && (cursor & 3) != 0 {
                let pad = 4 - (cursor & 3);
                items.push(ParsedLine {
                    line_no,
                    addr: cursor,
                    mnemonic: String::from(".pad"),
                    ops: vec![pad.to_string()],
                });
                cursor += pad;
            }
            items.push(ParsedLine {
                line_no,
                addr: cursor,
                mnemonic: mn,
                ops,
            });
            cursor += size;
        }
    }

    // Pass 2: emit exact little-endian bytes
    let mut bytes = Vec::with_capacity(cursor as usize);
    let emit_word = |buf: &mut Vec<u8>, w: u32| buf.extend_from_slice(&w.to_le_bytes());

    for item in items {
        let ln = item.line_no;
        let pc = item.addr;
        let mn = item.mnemonic.as_str();
        let ops = &item.ops;

        match mn {
            ".pad" => {
                let pad: usize = ops[0].parse().unwrap_or(0);
                bytes.resize(bytes.len() + pad, 0);
            }
            ".align" => {
                let p = parse_int(&ops[0], ln)? as u32;
                let align = 1usize << p.min(12);
                while (bytes.len() & (align - 1)) != 0 {
                    bytes.push(0);
                }
            }
            ".org" => {
                let target = parse_int(&ops[0], ln)? as usize;
                if target > bytes.len() {
                    bytes.resize(target, 0);
                }
            }
            ".space" => {
                let n = parse_int(&ops[0], ln)?.max(0) as usize;
                bytes.resize(bytes.len() + n, 0);
            }
            ".word" => {
                for tok in ops {
                    let v = resolve_target(tok, &labels, ln)?;
                    emit_word(&mut bytes, v);
                }
            }
            ".byte" => {
                for tok in ops {
                    let v = parse_int(tok, ln)? as u8;
                    bytes.push(v);
                }
            }
            ".asciz" | ".string" => {
                let mut lit = parse_string_literal(&ops[0], ln)?;
                lit.push(0);
                bytes.extend_from_slice(&lit);
            }
            ".ascii" => {
                let lit = parse_string_literal(&ops[0], ln)?;
                bytes.extend_from_slice(&lit);
            }

            // Pseudo-instructions
            "nop" => emit_word(&mut bytes, encode_i(0x13, 0, 0, 0, 0)),
            "mv" => {
                require_ops(ops, 2, ln, mn)?;
                emit_word(&mut bytes, encode_i(0x13, parse_reg(&ops[0], ln)?, 0, parse_reg(&ops[1], ln)?, 0));
            }
            "not" => {
                require_ops(ops, 2, ln, mn)?;
                emit_word(&mut bytes, encode_i(0x13, parse_reg(&ops[0], ln)?, 4, parse_reg(&ops[1], ln)?, -1));
            }
            "neg" => {
                require_ops(ops, 2, ln, mn)?;
                emit_word(&mut bytes, encode_r(0x33, parse_reg(&ops[0], ln)?, 0, 0, parse_reg(&ops[1], ln)?, 0x20));
            }
            "seqz" => {
                require_ops(ops, 2, ln, mn)?;
                emit_word(&mut bytes, encode_i(0x13, parse_reg(&ops[0], ln)?, 3, parse_reg(&ops[1], ln)?, 1));
            }
            "snez" => {
                require_ops(ops, 2, ln, mn)?;
                emit_word(&mut bytes, encode_r(0x33, parse_reg(&ops[0], ln)?, 3, 0, parse_reg(&ops[1], ln)?, 0x00));
            }
            "li" => {
                require_ops(ops, 2, ln, mn)?;
                let d = parse_reg(&ops[0], ln)?;
                let val = parse_int(&ops[1], ln)?;
                if (-2048..=2047).contains(&val) {
                    emit_word(&mut bytes, encode_i(0x13, d, 0, 0, val as i32));
                } else {
                    let (hi, lo) = split_hi_lo(val as i32);
                    emit_word(&mut bytes, encode_u(0x37, d, hi));
                    emit_word(&mut bytes, encode_i(0x13, d, 0, d, lo));
                }
            }
            "la" => {
                require_ops(ops, 2, ln, mn)?;
                let d = parse_reg(&ops[0], ln)?;
                let target = resolve_target(&ops[1], &labels, ln)?;
                let delta = target.wrapping_sub(pc) as i32;
                let (hi, lo) = split_hi_lo(delta);
                emit_word(&mut bytes, encode_u(0x17, d, hi));
                emit_word(&mut bytes, encode_i(0x13, d, 0, d, lo));
            }
            "j" => {
                require_ops(ops, 1, ln, mn)?;
                let target = resolve_target(&ops[0], &labels, ln)?;
                emit_word(&mut bytes, encode_j(0x6F, 0, target.wrapping_sub(pc) as i32));
            }
            "jr" => {
                require_ops(ops, 1, ln, mn)?;
                emit_word(&mut bytes, encode_i(0x67, 0, 0, parse_reg(&ops[0], ln)?, 0));
            }
            "ret" => emit_word(&mut bytes, encode_i(0x67, 0, 0, 1, 0)),
            "call" => {
                require_ops(ops, 1, ln, mn)?;
                let target = resolve_target(&ops[0], &labels, ln)?;
                emit_word(&mut bytes, encode_j(0x6F, 1, target.wrapping_sub(pc) as i32));
            }
            "beqz" | "bnez" | "blez" | "bgez" | "bltz" | "bgtz" => {
                require_ops(ops, 2, ln, mn)?;
                let r = parse_reg(&ops[0], ln)?;
                let off = resolve_target(&ops[1], &labels, ln)?.wrapping_sub(pc) as i32;
                let w = match mn {
                    "beqz" => encode_b(0x63, 0, r, 0, off),
                    "bnez" => encode_b(0x63, 1, r, 0, off),
                    "blez" => encode_b(0x63, 5, 0, r, off),
                    "bgez" => encode_b(0x63, 5, r, 0, off),
                    "bltz" => encode_b(0x63, 4, r, 0, off),
                    _ => encode_b(0x63, 4, 0, r, off),
                };
                emit_word(&mut bytes, w);
            }
            "bgt" | "ble" | "bgtu" | "bleu" => {
                require_ops(ops, 3, ln, mn)?;
                let r1 = parse_reg(&ops[0], ln)?;
                let r2 = parse_reg(&ops[1], ln)?;
                let off = resolve_target(&ops[2], &labels, ln)?.wrapping_sub(pc) as i32;
                let f3 = match mn {
                    "bgt" => 4,
                    "ble" => 5,
                    "bgtu" => 6,
                    _ => 7,
                };
                emit_word(&mut bytes, encode_b(0x63, f3, r2, r1, off));
            }

            // Base RV32I + RV32M instructions
            "lui" | "auipc" => {
                require_ops(ops, 2, ln, mn)?;
                let d = parse_reg(&ops[0], ln)?;
                let imm20 = (parse_int(&ops[1], ln)? as u32) << 12;
                let op = if mn == "lui" { 0x37 } else { 0x17 };
                emit_word(&mut bytes, encode_u(op, d, imm20));
            }
            "jal" => {
                if ops.len() == 1 {
                    let target = resolve_target(&ops[0], &labels, ln)?;
                    emit_word(&mut bytes, encode_j(0x6F, 1, target.wrapping_sub(pc) as i32));
                } else {
                    require_ops(ops, 2, ln, mn)?;
                    let d = parse_reg(&ops[0], ln)?;
                    let target = resolve_target(&ops[1], &labels, ln)?;
                    emit_word(&mut bytes, encode_j(0x6F, d, target.wrapping_sub(pc) as i32));
                }
            }
            "jalr" => {
                if ops.len() == 2 && ops[1].contains('(') {
                    let d = parse_reg(&ops[0], ln)?;
                    let (off, s1) = parse_mem_operand(&ops[1], ln)?;
                    emit_word(&mut bytes, encode_i(0x67, d, 0, s1, off));
                } else {
                    require_ops(ops, 3, ln, mn)?;
                    let d = parse_reg(&ops[0], ln)?;
                    let s1 = parse_reg(&ops[1], ln)?;
                    let off = parse_int(&ops[2], ln)? as i32;
                    emit_word(&mut bytes, encode_i(0x67, d, 0, s1, off));
                }
            }
            "beq" | "bne" | "blt" | "bge" | "bltu" | "bgeu" => {
                require_ops(ops, 3, ln, mn)?;
                let s1 = parse_reg(&ops[0], ln)?;
                let s2 = parse_reg(&ops[1], ln)?;
                let off = resolve_target(&ops[2], &labels, ln)?.wrapping_sub(pc) as i32;
                let f3 = match mn {
                    "beq" => 0,
                    "bne" => 1,
                    "blt" => 4,
                    "bge" => 5,
                    "bltu" => 6,
                    _ => 7,
                };
                emit_word(&mut bytes, encode_b(0x63, f3, s1, s2, off));
            }
            "lb" | "lh" | "lw" | "lbu" | "lhu" => {
                require_ops(ops, 2, ln, mn)?;
                let d = parse_reg(&ops[0], ln)?;
                let (off, s1) = parse_mem_operand(&ops[1], ln)?;
                let f3 = match mn {
                    "lb" => 0,
                    "lh" => 1,
                    "lw" => 2,
                    "lbu" => 4,
                    _ => 5,
                };
                emit_word(&mut bytes, encode_i(0x03, d, f3, s1, off));
            }
            "sb" | "sh" | "sw" => {
                require_ops(ops, 2, ln, mn)?;
                let s2 = parse_reg(&ops[0], ln)?;
                let (off, s1) = parse_mem_operand(&ops[1], ln)?;
                let f3 = match mn {
                    "sb" => 0,
                    "sh" => 1,
                    _ => 2,
                };
                emit_word(&mut bytes, encode_s(0x23, f3, s1, s2, off));
            }
            "addi" | "slti" | "sltiu" | "xori" | "ori" | "andi" | "slli" | "srli" | "srai" => {
                require_ops(ops, 3, ln, mn)?;
                let d = parse_reg(&ops[0], ln)?;
                let s1 = parse_reg(&ops[1], ln)?;
                let mut imm = parse_int(&ops[2], ln)? as i32;
                let f3 = match mn {
                    "addi" => 0,
                    "slli" => {
                        imm &= 0x1F;
                        1
                    }
                    "slti" => 2,
                    "sltiu" => 3,
                    "xori" => 4,
                    "srli" => {
                        imm &= 0x1F;
                        5
                    }
                    "srai" => {
                        imm = (imm & 0x1F) | 0x400;
                        5
                    }
                    "ori" => 6,
                    _ => 7,
                };
                emit_word(&mut bytes, encode_i(0x13, d, f3, s1, imm));
            }
            "add" | "sub" | "sll" | "slt" | "sltu" | "xor" | "srl" | "sra" | "or" | "and"
            | "mul" | "mulh" | "mulhsu" | "mulhu" | "div" | "divu" | "rem" | "remu" => {
                require_ops(ops, 3, ln, mn)?;
                let d = parse_reg(&ops[0], ln)?;
                let s1 = parse_reg(&ops[1], ln)?;
                let s2 = parse_reg(&ops[2], ln)?;
                let (f7, f3) = match mn {
                    "add" => (0x00, 0),
                    "sub" => (0x20, 0),
                    "sll" => (0x00, 1),
                    "slt" => (0x00, 2),
                    "sltu" => (0x00, 3),
                    "xor" => (0x00, 4),
                    "srl" => (0x00, 5),
                    "sra" => (0x20, 5),
                    "or" => (0x00, 6),
                    "and" => (0x00, 7),
                    "mul" => (0x01, 0),
                    "mulh" => (0x01, 1),
                    "mulhsu" => (0x01, 2),
                    "mulhu" => (0x01, 3),
                    "div" => (0x01, 4),
                    "divu" => (0x01, 5),
                    "rem" => (0x01, 6),
                    _ => (0x01, 7),
                };
                emit_word(&mut bytes, encode_r(0x33, d, f3, s1, s2, f7));
            }
            "fence" => emit_word(&mut bytes, 0x0000_000F),
            "ecall" => emit_word(&mut bytes, 0x0000_0073),
            "ebreak" => emit_word(&mut bytes, 0x0010_0073),
            other => {
                return Err(AsmError {
                    line: ln,
                    message: format!("unknown instruction or directive `{other}`"),
                });
            }
        }
    }

    Ok(AsmOutput { bytes, labels })
}
