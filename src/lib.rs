//! `rv32-forge` — Pure-Rust RV32IM RISC-V CPU Core, Assembler, Disassembler & MMIO SoC.

pub mod asm;
pub mod bus;
pub mod cpu;
pub mod demos;
pub mod isa;
pub mod png;
pub mod wasm_api;

#[cfg(test)]
mod tests {
    use crate::asm::assemble;
    use crate::bus::{FB_HEIGHT, FB_WIDTH};
    use crate::cpu::Rv32Cpu;
    use crate::demos::DEMOS;
    use crate::isa::disassemble;
    use crate::png::encode_rgba_png;
    use crate::wasm_api::{
        vm_assemble_and_load, vm_create, vm_cycles, vm_destroy, vm_load_demo_source,
        vm_refresh_disasm, vm_run,
    };

    fn run_asm(src: &str, max_steps: u32) -> Rv32Cpu {
        let out = assemble(src).expect("assembly must succeed");
        let mut cpu = Rv32Cpu::new();
        cpu.load_program(&out.bytes).expect("program load must succeed");
        cpu.run(max_steps);
        assert!(cpu.trap.is_none(), "unexpected CPU trap: {:?}", cpu.trap);
        cpu
    }

    #[test]
    fn rv32i_arithmetic_shifts_branches_and_x0_hardwired() {
        let src = r#"
            addi x0, x0, 99       # x0 must remain strictly 0
            li t0, 0x12345678
            li t1, -16
            srai t2, t1, 2        # -4
            srli t3, t1, 28       # 0xF
            add s0, t2, t3        # 11
            sub s1, t3, t2        # 19
            xor s2, s0, s1        # 11 ^ 19 = 24
            li a7, 10
            ecall
        "#;
        let cpu = run_asm(src, 100);
        assert!(cpu.halted);
        assert_eq!(cpu.regs[0], 0);
        assert_eq!(cpu.regs[5], 0x1234_5678);
        assert_eq!(cpu.regs[7] as i32, -4);
        assert_eq!(cpu.regs[28], 15);
        assert_eq!(cpu.regs[8] as i32, 11);
        assert_eq!(cpu.regs[9] as i32, 19);
        assert_eq!(cpu.regs[18], 24);
    }

    #[test]
    fn rv32m_mul_div_rem_and_riscv_edge_cases() {
        let src = r#"
            li a0, -7
            li a1, 6
            mul s0, a0, a1        # -42
            mulh s1, a0, a1       # -1 (sign extension upper bits)
            div s2, a0, zero      # RISC-V spec: div by 0 => -1
            rem s3, a0, zero      # RISC-V spec: rem by 0 => dividend (-7)
            li a2, -2147483648    # INT32_MIN
            li a3, -1
            div s4, a2, a3        # RISC-V spec: INT_MIN / -1 => INT_MIN
            rem s5, a2, a3        # RISC-V spec: INT_MIN % -1 => 0
            divu s6, a1, zero     # RISC-V spec: divu by 0 => 0xFFFF_FFFF
            li a4, 100
            li a5, 7
            div s7, a4, a5        # 14
            rem s8, a4, a5        # 2
            ebreak
        "#;
        let cpu = run_asm(src, 100);
        assert!(cpu.halted);
        assert_eq!(cpu.regs[8] as i32, -42);
        assert_eq!(cpu.regs[9] as i32, -1);
        assert_eq!(cpu.regs[18], u32::MAX);
        assert_eq!(cpu.regs[19] as i32, -7);
        assert_eq!(cpu.regs[20], i32::MIN as u32);
        assert_eq!(cpu.regs[21], 0);
        assert_eq!(cpu.regs[22], u32::MAX);
        assert_eq!(cpu.regs[23], 14);
        assert_eq!(cpu.regs[24], 2);
    }

    #[test]
    fn recursive_fibonacci_uses_stack_frame_and_jal_ret() {
        let src = r#"
            li a0, 10
            call fib
            mv s0, a0             # fib(10) = 55
            ebreak

        fib:
            li t0, 2
            blt a0, t0, fib_base
            addi sp, sp, -12
            sw ra, 8(sp)
            sw s1, 4(sp)
            sw a0, 0(sp)
            addi a0, a0, -1
            call fib
            mv s1, a0
            lw a0, 0(sp)
            addi a0, a0, -2
            call fib
            add a0, a0, s1
            lw s1, 4(sp)
            lw ra, 8(sp)
            addi sp, sp, 12
            ret
        fib_base:
            ret
        "#;
        let cpu = run_asm(src, 20_000);
        assert!(cpu.halted);
        assert_eq!(cpu.regs[8], 55);
    }

    #[test]
    fn all_builtin_demos_assemble_and_execute_cleanly() {
        // 1. Mandelbrot completes cleanly and writes colorful pixels + UART telemetry
        let m = run_asm(DEMOS[0].source, 2_000_000);
        assert!(m.halted, "Mandelbrot demo must complete cleanly");
        let uart = String::from_utf8_lossy(&m.bus.uart);
        assert!(uart.contains("Complete! Hardware cycles:"), "UART: {uart}");
        // Verify Mandelbrot PNG export works cleanly
        let png = encode_rgba_png(FB_WIDTH as u32, FB_HEIGHT as u32, &m.bus.fb, 2)
            .expect("PNG encode must succeed");
        assert_eq!(&png[0..8], &[137, 80, 78, 71, 13, 10, 26, 10]);

        // 2. Plasma shader runs 250k cycles without trapping and paints non-uniform pixels
        let p = run_asm(DEMOS[1].source, 250_000);
        assert!(p.trap.is_none());
        let first_px = [p.bus.fb[0], p.bus.fb[1], p.bus.fb[2], p.bus.fb[3]];
        assert!(
            p.bus.fb.as_chunks::<4>().0.iter().any(|px| *px != first_px),
            "plasma shader must draw varied RGB pixels"
        );

        // 3. Game of Life runs 400k cycles cleanly without trapping
        let l = run_asm(DEMOS[2].source, 400_000);
        assert!(l.trap.is_none());

        // 4. Sieve of Eratosthenes finds exact pi(4096) = 564 primes!
        let pr = run_asm(DEMOS[3].source, 1_500_000);
        assert!(pr.halted, "Primes demo must halt cleanly");
        let pr_uart = String::from_utf8_lossy(&pr.bus.uart);
        assert!(
            pr_uart.contains("Primes < 4096 found: 564"),
            "expected exact 564 primes < 4096, got: {pr_uart}"
        );
        assert!(pr_uart.contains("0 1 1 2 3 5 8 13 21 34 55 89 144 233"));
    }

    #[test]
    fn disassembler_and_wasm_c_abi_lifecycle() {
        let out = assemble("mul a0, a1, a2\naddi sp, sp, -16\n").expect("asm ok");
        let w0 = u32::from_le_bytes(out.bytes[0..4].try_into().unwrap());
        let w1 = u32::from_le_bytes(out.bytes[4..8].try_into().unwrap());
        assert_eq!(disassemble(w0, 0), "mul a0, a1, a2");
        assert_eq!(disassemble(w1, 4), "addi sp, sp, -16");

        // SAFETY: Exercise the exact C-ABI exported to WebAssembly
        unsafe {
            let vm = vm_create();
            assert!(!vm.is_null());
            let src_len = vm_load_demo_source(vm, 3);
            assert!(src_len > 100);
            assert_eq!(vm_assemble_and_load(vm), 1);
            let executed = vm_run(vm, 50_000);
            assert!(executed > 1000);
            assert!(vm_cycles(vm) >= executed);
            assert!(vm_refresh_disasm(vm, 10) > 20);
            vm_destroy(vm);
        }
    }
}
