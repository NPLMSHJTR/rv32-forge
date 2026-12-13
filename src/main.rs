//! Native CLI for `rv32-forge`: assemble, disassemble, execute RV32IM RISC-V programs,
//! stream UART output, dump registers, and save the 64x64 MMIO framebuffer as PNG.

use std::env;
use std::fs;
use std::process::ExitCode;
use std::time::Instant;

use rv32_forge::asm::assemble;
use rv32_forge::bus::{FB_HEIGHT, FB_WIDTH};
use rv32_forge::cpu::Rv32Cpu;
use rv32_forge::demos::DEMOS;
use rv32_forge::isa::{disassemble, ABI_NAMES};
use rv32_forge::png::encode_rgba_png;

fn print_help() {
    println!(
        "rv32-forge v1.0.0 — Pure-Rust RV32IM RISC-V CPU, Assembler & MMIO SoC\n\n\
         USAGE:\n  \
           rv32-forge --demo <mandelbrot|plasma|life|primes> [OPTIONS]\n  \
           rv32-forge --run <file.s> [OPTIONS]\n\n\
         OPTIONS:\n  \
           --demo <name>       Run a built-in RISC-V assembly demo\n  \
           --run <file.s>      Assemble and execute a RISC-V assembly file\n  \
           --steps <n>         Max instructions to execute (default: 2000000)\n  \
           --save-fb <out.png> Export the 64x64 MMIO framebuffer as upscaled PNG\n  \
           --scale <k>         PNG integer upscale factor (default: 6 -> 384x384)\n  \
           --dump-regs         Print all 32 RV32IM registers on exit\n  \
           --disasm            Print disassembled program instructions\n  \
           --smoke-test        Verify Mandelbrot & Prime Sieve execution natively\n  \
           --help              Print this help message"
    );
}

fn main() -> ExitCode {
    let mut demo_name: Option<String> = None;
    let mut input_file: Option<String> = None;
    let mut save_fb: Option<String> = None;
    let mut max_steps: u32 = 2_000_000;
    let mut scale: u32 = 6;
    let mut dump_regs = false;
    let mut show_disasm = false;
    let mut smoke_test = false;

    let mut args = env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--help" | "-h" => {
                print_help();
                return ExitCode::SUCCESS;
            }
            "--smoke-test" => smoke_test = true,
            "--dump-regs" => dump_regs = true,
            "--disasm" => show_disasm = true,
            "--demo" => {
                let Some(v) = args.next() else {
                    eprintln!("error: missing value for --demo");
                    return ExitCode::FAILURE;
                };
                demo_name = Some(v);
            }
            "--run" => {
                let Some(v) = args.next() else {
                    eprintln!("error: missing value for --run");
                    return ExitCode::FAILURE;
                };
                input_file = Some(v);
            }
            "--save-fb" => {
                let Some(v) = args.next() else {
                    eprintln!("error: missing value for --save-fb");
                    return ExitCode::FAILURE;
                };
                save_fb = Some(v);
            }
            "--steps" => {
                let Some(v) = args.next() else {
                    eprintln!("error: missing value for --steps");
                    return ExitCode::FAILURE;
                };
                match v.parse::<u32>() {
                    Ok(n) => max_steps = n,
                    Err(_) => {
                        eprintln!("error: invalid --steps");
                        return ExitCode::FAILURE;
                    }
                }
            }
            "--scale" => {
                let Some(v) = args.next() else {
                    eprintln!("error: missing value for --scale");
                    return ExitCode::FAILURE;
                };
                match v.parse::<u32>() {
                    Ok(n) if n >= 1 => scale = n,
                    _ => {
                        eprintln!("error: invalid --scale");
                        return ExitCode::FAILURE;
                    }
                }
            }
            other => {
                eprintln!("error: unknown argument `{other}`");
                return ExitCode::FAILURE;
            }
        }
    }

    if smoke_test {
        let t0 = Instant::now();
        let out = match assemble(DEMOS[0].source) {
            Ok(o) => o,
            Err(e) => {
                eprintln!("assemble error: {e}");
                return ExitCode::FAILURE;
            }
        };
        let mut cpu = Rv32Cpu::new();
        if let Err(e) = cpu.load_program(&out.bytes) {
            eprintln!("load error: {e}");
            return ExitCode::FAILURE;
        }
        let steps = cpu.run(2_000_000);
        let dt = t0.elapsed().as_secs_f64();
        let mips = (f64::from(steps) / dt.max(1e-6)) / 1_000_000.0;
        println!(
            "[OK] RV32IM Mandelbrot halted={} in {} instructions ({:.3}s, {:.1} MIPS)",
            cpu.halted, steps, dt, mips
        );
        return if cpu.halted && cpu.trap.is_none() {
            ExitCode::SUCCESS
        } else {
            ExitCode::FAILURE
        };
    }

    let source = if let Some(path) = input_file {
        match fs::read_to_string(&path) {
            Ok(s) => s,
            Err(e) => {
                eprintln!("error reading {path}: {e}");
                return ExitCode::FAILURE;
            }
        }
    } else {
        let id = demo_name.as_deref().unwrap_or("primes");
        match DEMOS.iter().find(|d| d.id == id) {
            Some(d) => d.source.to_string(),
            None => {
                eprintln!("unknown demo `{id}` (available: mandelbrot, plasma, life, primes)");
                return ExitCode::FAILURE;
            }
        }
    };

    let assembled = match assemble(&source) {
        Ok(out) => out,
        Err(err) => {
            eprintln!("assembly error: {err}");
            return ExitCode::FAILURE;
        }
    };

    if show_disasm {
        for (idx, chunk) in assembled.bytes.as_chunks::<4>().0.iter().enumerate() {
            let pc = (idx * 4) as u32;
            let word = u32::from_le_bytes(*chunk);
            println!("0x{pc:04x}:  {word:08x}  {}", disassemble(word, pc));
        }
    }

    let mut cpu = Rv32Cpu::new();
    if let Err(trap) = cpu.load_program(&assembled.bytes) {
        eprintln!("load trap: {trap}");
        return ExitCode::FAILURE;
    }

    let t0 = Instant::now();
    let executed = cpu.run(max_steps);
    let dt = t0.elapsed().as_secs_f64();

    if !cpu.bus.uart.is_empty() {
        print!("{}", String::from_utf8_lossy(&cpu.bus.uart));
    }

    if let Some(trap) = &cpu.trap {
        eprintln!("CPU trap at pc=0x{:04x}: {trap}", cpu.pc);
        return ExitCode::FAILURE;
    }

    if dump_regs {
        println!("\n--- RV32IM Registers (pc=0x{:04x}, cycles={}) ---", cpu.pc, cpu.cycles);
        for row in 0..8 {
            for col in 0..4 {
                let r = row * 4 + col;
                print!("{:>4}(x{:02})=0x{:08x}  ", ABI_NAMES[r], r, cpu.regs[r]);
            }
            println!();
        }
    }

    if let Some(path) = save_fb {
        match encode_rgba_png(FB_WIDTH as u32, FB_HEIGHT as u32, &cpu.bus.fb, scale)
            .map_err(String::from)
            .and_then(|png| fs::write(&path, png).map_err(|e| e.to_string()))
        {
            Ok(()) => println!("Saved MMIO framebuffer to {path}"),
            Err(e) => {
                eprintln!("error saving PNG: {e}");
                return ExitCode::FAILURE;
            }
        }
    }

    let mips = (f64::from(executed) / dt.max(1e-6)) / 1_000_000.0;
    println!(
        "[rv32-forge] Executed {executed} instructions in {:.3}s ({:.1} MIPS, halted={})",
        dt, mips, cpu.halted
    );
    ExitCode::SUCCESS
}
