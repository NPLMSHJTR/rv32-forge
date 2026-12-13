//! Complete RV32IM RISC-V 32-Bit Processor Core.

use crate::bus::{SocBus, Trap, RAM_SIZE};
use crate::isa::{funct3, funct7, imm_b, imm_i, imm_j, imm_s, imm_u, opcode, rd, rs1, rs2};

pub struct Rv32Cpu {
    pub regs: [u32; 32],
    pub pc: u32,
    pub cycles: u64,
    pub halted: bool,
    pub trap: Option<Trap>,
    pub last_written_reg: u8,
    pub bus: SocBus,
}

impl Default for Rv32Cpu {
    fn default() -> Self {
        Self::new()
    }
}

impl Rv32Cpu {
    pub fn new() -> Self {
        let mut cpu = Self {
            regs: [0; 32],
            pc: 0,
            cycles: 0,
            halted: false,
            trap: None,
            last_written_reg: 0,
            bus: SocBus::new(),
        };
        // Place stack pointer near top of 64 KB RAM
        cpu.regs[2] = (RAM_SIZE as u32) - 16;
        cpu
    }

    pub fn load_program(&mut self, bytes: &[u8]) -> Result<(), Trap> {
        self.regs = [0; 32];
        self.regs[2] = (RAM_SIZE as u32) - 16;
        self.pc = 0;
        self.cycles = 0;
        self.halted = false;
        self.trap = None;
        self.last_written_reg = 0;
        self.bus.load_program(bytes)
    }

    #[inline]
    fn write_reg(&mut self, idx: usize, val: u32) {
        if idx != 0 {
            self.regs[idx] = val;
            self.last_written_reg = idx as u8;
        }
    }

    fn handle_ecall(&mut self) {
        let syscall = self.regs[17]; // a7
        match syscall {
            1 => {
                // Print signed 32-bit integer in a0
                let v = self.regs[10] as i32;
                self.bus.push_uart_str(&v.to_string());
            }
            4 => {
                // Print null-terminated string at address a0
                let mut addr = self.regs[10];
                for _ in 0..4096 {
                    match self.bus.read_u8(addr, self.cycles) {
                        Ok(0) | Err(_) => break,
                        Ok(b) => {
                            self.bus.push_uart_byte(b);
                            addr = addr.wrapping_add(1);
                        }
                    }
                }
            }
            11 => {
                // Print ASCII character in a0
                self.bus.push_uart_byte((self.regs[10] & 0xFF) as u8);
            }
            10 | 93 => {
                self.halted = true;
            }
            _ => {
                self.halted = true;
            }
        }
    }

    /// Execute exactly one RV32IM instruction at `self.pc`.
    pub fn step(&mut self) -> Result<(), Trap> {
        if self.halted {
            return Ok(());
        }
        if (self.pc & 0x3) != 0 {
            let err = Trap::MisalignedAccess(self.pc);
            self.trap = Some(err.clone());
            self.halted = true;
            return Err(err);
        }

        let inst = match self.bus.read_u32(self.pc, self.cycles) {
            Ok(w) => w,
            Err(e) => {
                self.trap = Some(e.clone());
                self.halted = true;
                return Err(e);
            }
        };

        self.last_written_reg = 0;
        let op = opcode(inst);
        let d = rd(inst);
        let s1 = rs1(inst);
        let s2 = rs2(inst);
        let f3 = funct3(inst);
        let f7 = funct7(inst);
        let v1 = self.regs[s1];
        let v2 = self.regs[s2];
        let mut next_pc = self.pc.wrapping_add(4);

        let result: Result<(), Trap> = match op {
            // LUI
            0x37 => {
                self.write_reg(d, imm_u(inst));
                Ok(())
            }
            // AUIPC
            0x17 => {
                self.write_reg(d, self.pc.wrapping_add(imm_u(inst)));
                Ok(())
            }
            // JAL
            0x6F => {
                let offset = imm_j(inst) as u32;
                self.write_reg(d, next_pc);
                next_pc = self.pc.wrapping_add(offset);
                Ok(())
            }
            // JALR
            0x67 => {
                let target = v1.wrapping_add(imm_i(inst) as u32) & !1;
                self.write_reg(d, next_pc);
                next_pc = target;
                Ok(())
            }
            // Branch
            0x63 => {
                let take = match f3 {
                    0 => v1 == v2,
                    1 => v1 != v2,
                    4 => (v1 as i32) < (v2 as i32),
                    5 => (v1 as i32) >= (v2 as i32),
                    6 => v1 < v2,
                    7 => v1 >= v2,
                    _ => return self.fail(Trap::IllegalInstruction(inst)),
                };
                if take {
                    next_pc = self.pc.wrapping_add(imm_b(inst) as u32);
                }
                Ok(())
            }
            // Loads
            0x03 => {
                let addr = v1.wrapping_add(imm_i(inst) as u32);
                let val = match f3 {
                    0 => self.bus.read_u8(addr, self.cycles).map(|b| (b as i8) as i32 as u32),
                    1 => self.bus.read_u16(addr, self.cycles).map(|h| (h as i16) as i32 as u32),
                    2 => self.bus.read_u32(addr, self.cycles),
                    4 => self.bus.read_u8(addr, self.cycles).map(u32::from),
                    5 => self.bus.read_u16(addr, self.cycles).map(u32::from),
                    _ => Err(Trap::IllegalInstruction(inst)),
                };
                match val {
                    Ok(v) => {
                        self.write_reg(d, v);
                        Ok(())
                    }
                    Err(e) => Err(e),
                }
            }
            // Stores
            0x23 => {
                let addr = v1.wrapping_add(imm_s(inst) as u32);
                match f3 {
                    0 => self.bus.write_u8(addr, (v2 & 0xFF) as u8),
                    1 => self.bus.write_u16(addr, (v2 & 0xFFFF) as u16),
                    2 => self.bus.write_u32(addr, v2),
                    _ => Err(Trap::IllegalInstruction(inst)),
                }
            }
            // ALU Immediate
            0x13 => {
                let imm = imm_i(inst);
                let shamt = (imm as u32) & 0x1F;
                let out = match f3 {
                    0 => v1.wrapping_add(imm as u32),
                    1 => v1 << shamt,
                    2 => u32::from((v1 as i32) < imm),
                    3 => u32::from(v1 < (imm as u32)),
                    4 => v1 ^ (imm as u32),
                    5 => {
                        if f7 == 0x20 {
                            ((v1 as i32) >> shamt) as u32
                        } else {
                            v1 >> shamt
                        }
                    }
                    6 => v1 | (imm as u32),
                    7 => v1 & (imm as u32),
                    _ => return self.fail(Trap::IllegalInstruction(inst)),
                };
                self.write_reg(d, out);
                Ok(())
            }
            // ALU Register + RV32M Multiply/Divide
            0x33 => {
                let shamt = v2 & 0x1F;
                let out = match (f7, f3) {
                    (0x00, 0) => v1.wrapping_add(v2),
                    (0x20, 0) => v1.wrapping_sub(v2),
                    (0x00, 1) => v1 << shamt,
                    (0x00, 2) => u32::from((v1 as i32) < (v2 as i32)),
                    (0x00, 3) => u32::from(v1 < v2),
                    (0x00, 4) => v1 ^ v2,
                    (0x00, 5) => v1 >> shamt,
                    (0x20, 5) => ((v1 as i32) >> shamt) as u32,
                    (0x00, 6) => v1 | v2,
                    (0x00, 7) => v1 & v2,
                    // M-extension exact RISC-V spec semantics
                    (0x01, 0) => v1.wrapping_mul(v2),
                    (0x01, 1) => {
                        let prod = i64::from(v1 as i32) * i64::from(v2 as i32);
                        (prod >> 32) as u32
                    }
                    (0x01, 2) => {
                        let prod = i64::from(v1 as i32) * i64::from(v2);
                        (prod >> 32) as u32
                    }
                    (0x01, 3) => {
                        let prod = u64::from(v1) * u64::from(v2);
                        (prod >> 32) as u32
                    }
                    (0x01, 4) => {
                        let a = v1 as i32;
                        let b = v2 as i32;
                        if b == 0 {
                            u32::MAX
                        } else if a == i32::MIN && b == -1 {
                            i32::MIN as u32
                        } else {
                            (a / b) as u32
                        }
                    }
                    (0x01, 5) => {
                        if v2 == 0 {
                            u32::MAX
                        } else {
                            v1 / v2
                        }
                    }
                    (0x01, 6) => {
                        let a = v1 as i32;
                        let b = v2 as i32;
                        if b == 0 {
                            v1
                        } else if a == i32::MIN && b == -1 {
                            0
                        } else {
                            (a % b) as u32
                        }
                    }
                    (0x01, 7) => {
                        if v2 == 0 {
                            v1
                        } else {
                            v1 % v2
                        }
                    }
                    _ => return self.fail(Trap::IllegalInstruction(inst)),
                };
                self.write_reg(d, out);
                Ok(())
            }
            // FENCE (no-op)
            0x0F => Ok(()),
            // SYSTEM (ECALL / EBREAK)
            0x73 => {
                if inst == 0x0000_0073 {
                    self.handle_ecall();
                    Ok(())
                } else if inst == 0x0010_0073 {
                    self.halted = true;
                    Ok(())
                } else {
                    Err(Trap::IllegalInstruction(inst))
                }
            }
            _ => Err(Trap::IllegalInstruction(inst)),
        };

        match result {
            Ok(()) => {
                self.regs[0] = 0;
                self.pc = next_pc;
                self.cycles += 1;
                Ok(())
            }
            Err(e) => self.fail(e),
        }
    }

    fn fail(&mut self, trap: Trap) -> Result<(), Trap> {
        self.trap = Some(trap.clone());
        self.halted = true;
        Err(trap)
    }

    /// Run up to `max_steps` instructions, returning the exact count executed.
    pub fn run(&mut self, max_steps: u32) -> u32 {
        let mut count = 0;
        while count < max_steps && !self.halted {
            if self.step().is_err() {
                break;
            }
            count += 1;
        }
        count
    }
}
