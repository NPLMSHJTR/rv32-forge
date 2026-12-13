# rv32-forge

**Zero-Dependency Pure-Rust `RV32IM` RISC-V CPU Core, Two-Pass Assembler, Disassembler & 64×64 MMIO GPU/UART SoC** — compiled from one Rust codebase to **both real-time WebAssembly (`wasm32-unknown-unknown`)** and **native Windows/Linux/macOS binaries**.

[![CI](https://github.com/NPLMSHJTR/rv32-forge/actions/workflows/ci.yml/badge.svg)](https://github.com/NPLMSHJTR/rv32-forge/actions/workflows/ci.yml)
[![Pages](https://github.com/NPLMSHJTR/rv32-forge/actions/workflows/pages.yml/badge.svg)](https://nplmshjtr.github.io/rv32-forge/)

**Live Interactive RISC-V CPU Studio (Rust WASM):** https://nplmshjtr.github.io/rv32-forge/

## Architecture & Systems Features

- **Complete `RV32IM` 32-Bit RISC-V Core**: Implements all base RV32I integer instructions (LUI, AUIPC, JAL/JALR, 6 branches, 5 loads, 3 stores, 19 ALU/shift ops, ECALL/EBREAK) plus the full **M-Extension** (`MUL`, `MULH`, `MULHSU`, `MULHU`, `DIV`, `DIVU`, `REM`, `REMU`) including exact RISC-V division-by-zero and `INT_MIN / -1` semantics.
- **Built-in Two-Pass Assembler & Disassembler**: Supports labels, comments, ABI register aliases (`zero`, `ra`, `sp`, `t0–t6`, `s0–s11`, `a0–a7`), pseudo-instructions (`li`, `la`, `mv`, `nop`, `call`, `ret`, `j`, `bgt`, `ble`, `beqz`, `bnez`, etc.), and `.word`/`.byte`/`.asciz`/`.org`/`.align` directives — running natively inside WebAssembly!
- **Memory-Mapped SoC Bus**:
  - `0x0000_0000 .. 0x0000_FFFF`: 64 KB Little-Endian RAM
  - `0x1000_0000`: UART TX Serial Console
  - `0x2000_0000 .. 0x2000_3FFF`: `64×64` RGBA8 Live Pixel Framebuffer
  - `0x3000_0000` / `0x3000_0004`: Hardware Cycle Counter & XorShift32 PRNG
- **4 Preloaded Authentic RV32IM Assembly Programs**:
  1. **Fixed-Point Mandelbrot Fractal** (`Q10` complex arithmetic using hardware `MUL`)
  2. **Real-Time Animated Plasma Wave Shader** (64-entry sine LUT streaming at 60 FPS)
  3. **Conway's Game of Life (`B3/S23`)** (double-buffered toroidal cellular automaton in RAM)
  4. **Sieve of Eratosthenes (`π(4096) = 564`) + Prime Star Map + Fibonacci UART**
- **Zero External Crate Dependencies**: Pure Rust stdlib (`Cargo.toml` has **0 crates**), including a built-in pure-Rust PNG encoder to snapshot the `64×64` MMIO display from CLI.

## Native CLI Usage

```bash
cargo build --release --bin rv32-forge
./target/release/rv32-forge --demo mandelbrot --save-fb mandelbrot.png --dump-regs
./target/release/rv32-forge --demo primes --disasm
./target/release/rv32-forge --run my_program.s --steps 500000
```

## License

MIT — see [LICENSE](LICENSE).
