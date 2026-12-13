//! Memory-Mapped SoC Bus: 64 KB RAM + UART TX + 64x64 RGBA Framebuffer + Hardware Timers/PRNG.

pub const RAM_SIZE: usize = 65_536;
pub const UART_TX_ADDR: u32 = 0x1000_0000;
pub const FB_BASE_ADDR: u32 = 0x2000_0000;
pub const FB_WIDTH: usize = 64;
pub const FB_HEIGHT: usize = 64;
pub const FB_SIZE: usize = FB_WIDTH * FB_HEIGHT * 4;
pub const CYCLE_REG_ADDR: u32 = 0x3000_0000;
pub const RNG_REG_ADDR: u32 = 0x3000_0004;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Trap {
    IllegalInstruction(u32),
    MisalignedAccess(u32),
    MemoryFault(u32),
}

impl std::fmt::Display for Trap {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::IllegalInstruction(w) => write!(f, "illegal instruction 0x{w:08x}"),
            Self::MisalignedAccess(a) => write!(f, "misaligned memory access at 0x{a:08x}"),
            Self::MemoryFault(a) => write!(f, "out-of-bounds memory fault at 0x{a:08x}"),
        }
    }
}

pub struct SocBus {
    pub ram: Vec<u8>,
    pub fb: Vec<u8>,
    pub uart: Vec<u8>,
    rng_state: u32,
}

impl Default for SocBus {
    fn default() -> Self {
        Self::new()
    }
}

impl SocBus {
    pub fn new() -> Self {
        let mut fb = vec![0u8; FB_SIZE];
        // Initialize opaque dark background (A = 255)
        for px in fb.as_chunks_mut::<4>().0 {
            px[0] = 6;
            px[1] = 10;
            px[2] = 20;
            px[3] = 255;
        }
        Self {
            ram: vec![0u8; RAM_SIZE],
            fb,
            uart: Vec::with_capacity(1024),
            rng_state: 0xA5A5_1337,
        }
    }

    pub fn reset(&mut self) {
        self.ram.fill(0);
        for px in self.fb.as_chunks_mut::<4>().0 {
            px[0] = 6;
            px[1] = 10;
            px[2] = 20;
            px[3] = 255;
        }
        self.uart.clear();
        self.rng_state = 0xA5A5_1337;
    }

    pub fn load_program(&mut self, bytes: &[u8]) -> Result<(), Trap> {
        if bytes.len() > RAM_SIZE {
            return Err(Trap::MemoryFault(bytes.len() as u32));
        }
        self.reset();
        self.ram[..bytes.len()].copy_from_slice(bytes);
        Ok(())
    }

    pub fn push_uart_byte(&mut self, b: u8) {
        if self.uart.len() < 16_384 {
            self.uart.push(b);
        }
    }

    pub fn push_uart_str(&mut self, s: &str) {
        for &b in s.as_bytes() {
            self.push_uart_byte(b);
        }
    }

    fn next_rng(&mut self) -> u32 {
        let mut x = self.rng_state;
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        self.rng_state = x;
        x
    }

    pub fn read_u8(&mut self, addr: u32, cycles: u64) -> Result<u8, Trap> {
        let a = addr as usize;
        if a < RAM_SIZE {
            return Ok(self.ram[a]);
        }
        if (FB_BASE_ADDR..FB_BASE_ADDR + FB_SIZE as u32).contains(&addr) {
            return Ok(self.fb[(addr - FB_BASE_ADDR) as usize]);
        }
        if addr == CYCLE_REG_ADDR {
            return Ok((cycles & 0xFF) as u8);
        }
        if addr == RNG_REG_ADDR {
            return Ok((self.next_rng() & 0xFF) as u8);
        }
        Err(Trap::MemoryFault(addr))
    }

    pub fn read_u16(&mut self, addr: u32, cycles: u64) -> Result<u16, Trap> {
        let lo = u16::from(self.read_u8(addr, cycles)?);
        let hi = u16::from(self.read_u8(addr.wrapping_add(1), cycles)?);
        Ok(lo | (hi << 8))
    }

    pub fn read_u32(&mut self, addr: u32, cycles: u64) -> Result<u32, Trap> {
        if addr == CYCLE_REG_ADDR {
            return Ok(cycles as u32);
        }
        if addr == RNG_REG_ADDR {
            return Ok(self.next_rng());
        }
        let a = addr as usize;
        if a + 4 <= RAM_SIZE {
            return Ok(u32::from_le_bytes([
                self.ram[a],
                self.ram[a + 1],
                self.ram[a + 2],
                self.ram[a + 3],
            ]));
        }
        if addr >= FB_BASE_ADDR && (addr - FB_BASE_ADDR) as usize + 4 <= FB_SIZE {
            let off = (addr - FB_BASE_ADDR) as usize;
            return Ok(u32::from_le_bytes([
                self.fb[off],
                self.fb[off + 1],
                self.fb[off + 2],
                self.fb[off + 3],
            ]));
        }
        Err(Trap::MemoryFault(addr))
    }

    pub fn write_u8(&mut self, addr: u32, val: u8) -> Result<(), Trap> {
        if addr == UART_TX_ADDR {
            self.push_uart_byte(val);
            return Ok(());
        }
        let a = addr as usize;
        if a < RAM_SIZE {
            self.ram[a] = val;
            return Ok(());
        }
        if (FB_BASE_ADDR..FB_BASE_ADDR + FB_SIZE as u32).contains(&addr) {
            self.fb[(addr - FB_BASE_ADDR) as usize] = val;
            return Ok(());
        }
        Err(Trap::MemoryFault(addr))
    }

    pub fn write_u16(&mut self, addr: u32, val: u16) -> Result<(), Trap> {
        self.write_u8(addr, (val & 0xFF) as u8)?;
        self.write_u8(addr.wrapping_add(1), (val >> 8) as u8)
    }

    pub fn write_u32(&mut self, addr: u32, val: u32) -> Result<(), Trap> {
        if addr == UART_TX_ADDR {
            self.push_uart_byte((val & 0xFF) as u8);
            return Ok(());
        }
        let bytes = val.to_le_bytes();
        let a = addr as usize;
        if a + 4 <= RAM_SIZE {
            self.ram[a..a + 4].copy_from_slice(&bytes);
            return Ok(());
        }
        if addr >= FB_BASE_ADDR && (addr - FB_BASE_ADDR) as usize + 4 <= FB_SIZE {
            let off = (addr - FB_BASE_ADDR) as usize;
            self.fb[off..off + 4].copy_from_slice(&bytes);
            return Ok(());
        }
        Err(Trap::MemoryFault(addr))
    }
}
