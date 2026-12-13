//! RV32IM Instruction Bit-Field Helpers, Register ABI Table, and Canonical Disassembler.

pub const ABI_NAMES: [&str; 32] = [
    "zero", "ra", "sp", "gp", "tp", "t0", "t1", "t2", "s0", "s1", "a0", "a1", "a2", "a3", "a4",
    "a5", "a6", "a7", "s2", "s3", "s4", "s5", "s6", "s7", "s8", "s9", "s10", "s11", "t3", "t4",
    "t5", "t6",
];

#[inline]
pub fn reg_name(idx: usize) -> &'static str {
    ABI_NAMES.get(idx).copied().unwrap_or("x?")
}

#[inline]
pub fn opcode(inst: u32) -> u32 {
    inst & 0x7F
}

#[inline]
pub fn rd(inst: u32) -> usize {
    ((inst >> 7) & 0x1F) as usize
}

#[inline]
pub fn funct3(inst: u32) -> u32 {
    (inst >> 12) & 0x7
}

#[inline]
pub fn rs1(inst: u32) -> usize {
    ((inst >> 15) & 0x1F) as usize
}

#[inline]
pub fn rs2(inst: u32) -> usize {
    ((inst >> 20) & 0x1F) as usize
}

#[inline]
pub fn funct7(inst: u32) -> u32 {
    (inst >> 25) & 0x7F
}

#[inline]
pub fn imm_i(inst: u32) -> i32 {
    (inst as i32) >> 20
}

#[inline]
pub fn imm_s(inst: u32) -> i32 {
    let raw = ((inst >> 7) & 0x1F) | (((inst >> 25) & 0x7F) << 5);
    ((raw as i32) << 20) >> 20
}

#[inline]
pub fn imm_b(inst: u32) -> i32 {
    let b11 = (inst >> 7) & 0x1;
    let b4_1 = (inst >> 8) & 0xF;
    let b10_5 = (inst >> 25) & 0x3F;
    let b12 = (inst >> 31) & 0x1;
    let raw = (b4_1 << 1) | (b10_5 << 5) | (b11 << 11) | (b12 << 12);
    ((raw as i32) << 19) >> 19
}

#[inline]
pub fn imm_u(inst: u32) -> u32 {
    inst & 0xFFFF_F000
}

#[inline]
pub fn imm_j(inst: u32) -> i32 {
    let b19_12 = (inst >> 12) & 0xFF;
    let b11 = (inst >> 20) & 0x1;
    let b10_1 = (inst >> 21) & 0x3FF;
    let b20 = (inst >> 31) & 0x1;
    let raw = (b10_1 << 1) | (b11 << 11) | (b19_12 << 12) | (b20 << 20);
    ((raw as i32) << 11) >> 11
}

/// Encode R-type instruction word.
#[inline]
pub fn encode_r(op: u32, d: u32, f3: u32, s1: u32, s2: u32, f7: u32) -> u32 {
    (f7 << 25) | ((s2 & 0x1F) << 20) | ((s1 & 0x1F) << 15) | ((f3 & 0x7) << 12) | ((d & 0x1F) << 7) | (op & 0x7F)
}

/// Encode I-type instruction word.
#[inline]
pub fn encode_i(op: u32, d: u32, f3: u32, s1: u32, imm: i32) -> u32 {
    (((imm as u32) & 0xFFF) << 20) | ((s1 & 0x1F) << 15) | ((f3 & 0x7) << 12) | ((d & 0x1F) << 7) | (op & 0x7F)
}

/// Encode S-type instruction word.
#[inline]
pub fn encode_s(op: u32, f3: u32, s1: u32, s2: u32, imm: i32) -> u32 {
    let u = imm as u32;
    let hi = (u >> 5) & 0x7F;
    let lo = u & 0x1F;
    (hi << 25) | ((s2 & 0x1F) << 20) | ((s1 & 0x1F) << 15) | ((f3 & 0x7) << 12) | (lo << 7) | (op & 0x7F)
}

/// Encode B-type branch instruction word (byte offset must be even and fit signed 13-bit).
#[inline]
pub fn encode_b(op: u32, f3: u32, s1: u32, s2: u32, offset: i32) -> u32 {
    let u = offset as u32;
    let b12 = (u >> 12) & 0x1;
    let b11 = (u >> 11) & 0x1;
    let b10_5 = (u >> 5) & 0x3F;
    let b4_1 = (u >> 1) & 0xF;
    (b12 << 31)
        | (b10_5 << 25)
        | ((s2 & 0x1F) << 20)
        | ((s1 & 0x1F) << 15)
        | ((f3 & 0x7) << 12)
        | (b4_1 << 8)
        | (b11 << 7)
        | (op & 0x7F)
}

/// Encode U-type instruction word (`imm20` is upper 20 bits already in bits 31..12).
#[inline]
pub fn encode_u(op: u32, d: u32, imm_upper: u32) -> u32 {
    (imm_upper & 0xFFFF_F000) | ((d & 0x1F) << 7) | (op & 0x7F)
}

/// Encode J-type jump instruction word (byte offset must be even and fit signed 21-bit).
#[inline]
pub fn encode_j(op: u32, d: u32, offset: i32) -> u32 {
    let u = offset as u32;
    let b20 = (u >> 20) & 0x1;
    let b19_12 = (u >> 12) & 0xFF;
    let b11 = (u >> 11) & 0x1;
    let b10_1 = (u >> 1) & 0x3FF;
    (b20 << 31) | (b10_1 << 21) | (b11 << 20) | (b19_12 << 12) | ((d & 0x1F) << 7) | (op & 0x7F)
}

/// Disassemble any raw 32-bit RV32IM machine word at `pc` into canonical RISC-V assembly.
pub fn disassemble(inst: u32, pc: u32) -> String {
    let op = opcode(inst);
    let d = reg_name(rd(inst));
    let s1 = reg_name(rs1(inst));
    let s2 = reg_name(rs2(inst));
    let f3 = funct3(inst);
    let f7 = funct7(inst);

    match op {
        0x37 => format!("lui {d}, 0x{:x}", imm_u(inst) >> 12),
        0x17 => format!("auipc {d}, 0x{:x}", imm_u(inst) >> 12),
        0x6F => {
            let target = pc.wrapping_add(imm_j(inst) as u32);
            format!("jal {d}, 0x{target:04x}")
        }
        0x67 => format!("jalr {d}, {s1}, {}", imm_i(inst)),
        0x63 => {
            let mn = match f3 {
                0 => "beq",
                1 => "bne",
                4 => "blt",
                5 => "bge",
                6 => "bltu",
                7 => "bgeu",
                _ => "b?",
            };
            let target = pc.wrapping_add(imm_b(inst) as u32);
            format!("{mn} {s1}, {s2}, 0x{target:04x}")
        }
        0x03 => {
            let mn = match f3 {
                0 => "lb",
                1 => "lh",
                2 => "lw",
                4 => "lbu",
                5 => "lhu",
                _ => "l?",
            };
            format!("{mn} {d}, {}({s1})", imm_i(inst))
        }
        0x23 => {
            let mn = match f3 {
                0 => "sb",
                1 => "sh",
                2 => "sw",
                _ => "s?",
            };
            format!("{mn} {s2}, {}({s1})", imm_s(inst))
        }
        0x13 => {
            let imm = imm_i(inst);
            match f3 {
                0 => {
                    if inst == 0x0000_0013 {
                        String::from("nop")
                    } else {
                        format!("addi {d}, {s1}, {imm}")
                    }
                }
                1 => format!("slli {d}, {s1}, {}", imm & 0x1F),
                2 => format!("slti {d}, {s1}, {imm}"),
                3 => format!("sltiu {d}, {s1}, {imm}"),
                4 => format!("xori {d}, {s1}, {imm}"),
                5 => {
                    if f7 == 0x20 {
                        format!("srai {d}, {s1}, {}", imm & 0x1F)
                    } else {
                        format!("srli {d}, {s1}, {}", imm & 0x1F)
                    }
                }
                6 => format!("ori {d}, {s1}, {imm}"),
                7 => format!("andi {d}, {s1}, {imm}"),
                _ => format!(".word 0x{inst:08x}"),
            }
        }
        0x33 => {
            let mn = match (f7, f3) {
                (0x00, 0) => "add",
                (0x20, 0) => "sub",
                (0x00, 1) => "sll",
                (0x00, 2) => "slt",
                (0x00, 3) => "sltu",
                (0x00, 4) => "xor",
                (0x00, 5) => "srl",
                (0x20, 5) => "sra",
                (0x00, 6) => "or",
                (0x00, 7) => "and",
                (0x01, 0) => "mul",
                (0x01, 1) => "mulh",
                (0x01, 2) => "mulhsu",
                (0x01, 3) => "mulhu",
                (0x01, 4) => "div",
                (0x01, 5) => "divu",
                (0x01, 6) => "rem",
                (0x01, 7) => "remu",
                _ => return format!(".word 0x{inst:08x}"),
            };
            format!("{mn} {d}, {s1}, {s2}")
        }
        0x0F => String::from("fence"),
        0x73 => {
            if inst == 0x0000_0073 {
                String::from("ecall")
            } else if inst == 0x0010_0073 {
                String::from("ebreak")
            } else {
                format!(".word 0x{inst:08x}")
            }
        }
        _ => format!(".word 0x{inst:08x}"),
    }
}
