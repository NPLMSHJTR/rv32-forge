//! WebAssembly C-ABI Exports for `rv32-forge` using explicit heap handles (`Box::into_raw`).
//! Exposes live assembly compilation, single-stepping, batch execution, register inspection,
//! disassembly, UART output, and 64x64 MMIO RGBA framebuffer directly to JavaScript.

use std::fmt::Write as _;
use std::ptr;
use std::slice;

use crate::asm::assemble;
use crate::cpu::Rv32Cpu;
use crate::demos::DEMOS;
use crate::isa::disassemble;

pub struct WasmVm {
    cpu: Rv32Cpu,
    source_buf: Vec<u8>,
    status_buf: Vec<u8>,
    disasm_buf: Vec<u8>,
}

#[no_mangle]
pub extern "C" fn vm_create() -> *mut WasmVm {
    Box::into_raw(Box::new(WasmVm {
        cpu: Rv32Cpu::new(),
        source_buf: Vec::with_capacity(8192),
        status_buf: Vec::with_capacity(256),
        disasm_buf: Vec::with_capacity(4096),
    }))
}

/// Reserve `len` bytes in the internal source buffer and return a writable pointer for JS UTF-8 upload.
///
/// # Safety
/// `ptr` must be null or a valid pointer returned by `vm_create`.
#[no_mangle]
pub unsafe extern "C" fn vm_alloc_source(ptr: *mut WasmVm, len: usize) -> *mut u8 {
    let Some(vm) = ptr.as_mut() else {
        return ptr::null_mut();
    };
    vm.source_buf.resize(len, 0);
    vm.source_buf.as_mut_ptr()
}

/// Assemble the UTF-8 source buffer previously copied into `vm_alloc_source` and flash RAM.
/// Returns `1` on success, `0` on assembly error (human-readable status stored in `vm_status_ptr`).
///
/// # Safety
/// `ptr` must be null or a valid pointer returned by `vm_create`.
#[no_mangle]
pub unsafe extern "C" fn vm_assemble_and_load(ptr: *mut WasmVm) -> u32 {
    let Some(vm) = ptr.as_mut() else {
        return 0;
    };
    let Ok(src) = std::str::from_utf8(&vm.source_buf) else {
        vm.status_buf = b"UTF-8 decode error in assembly source".to_vec();
        return 0;
    };
    match assemble(src) {
        Ok(out) => {
            if let Err(trap) = vm.cpu.load_program(&out.bytes) {
                vm.status_buf = format!("Load fault: {trap}").into_bytes();
                return 0;
            }
            vm.status_buf = format!(
                "Assembled {} bytes ({} instructions, {} labels)",
                out.bytes.len(),
                out.bytes.len() / 4,
                out.labels.len()
            )
            .into_bytes();
            1
        }
        Err(err) => {
            vm.status_buf = format!("Assembly error at {err}").into_bytes();
            0
        }
    }
}

/// Load a built-in demo by index (`0..3`) and return pointer to its assembly source text.
///
/// # Safety
/// `ptr` must be null or a valid pointer returned by `vm_create`.
#[no_mangle]
pub unsafe extern "C" fn vm_load_demo_source(ptr: *mut WasmVm, demo_idx: usize) -> usize {
    let Some(vm) = ptr.as_mut() else {
        return 0;
    };
    let idx = demo_idx.min(DEMOS.len() - 1);
    vm.source_buf.clear();
    vm.source_buf.extend_from_slice(DEMOS[idx].source.as_bytes());
    vm.source_buf.len()
}

/// Pointer to current UTF-8 assembly source buffer.
///
/// # Safety
/// `ptr` must be null or a valid pointer returned by `vm_create`.
#[no_mangle]
pub unsafe extern "C" fn vm_source_ptr(ptr: *const WasmVm) -> *const u8 {
    match ptr.as_ref() {
        Some(vm) => vm.source_buf.as_ptr(),
        None => ptr::null(),
    }
}

/// Execute up to `steps` RV32IM instructions; returns exact instruction count executed.
///
/// # Safety
/// `ptr` must be null or a valid pointer returned by `vm_create`.
#[no_mangle]
pub unsafe extern "C" fn vm_run(ptr: *mut WasmVm, steps: u32) -> u32 {
    let Some(vm) = ptr.as_mut() else {
        return 0;
    };
    vm.cpu.run(steps)
}

/// Pointer to `32 x u32` register file (`x0..x31`).
///
/// # Safety
/// `ptr` must be null or a valid pointer returned by `vm_create`.
#[no_mangle]
pub unsafe extern "C" fn vm_regs_ptr(ptr: *const WasmVm) -> *const u32 {
    match ptr.as_ref() {
        Some(vm) => vm.cpu.regs.as_ptr(),
        None => ptr::null(),
    }
}

/// Current program counter `pc`.
///
/// # Safety
/// `ptr` must be null or a valid pointer returned by `vm_create`.
#[no_mangle]
pub unsafe extern "C" fn vm_pc(ptr: *const WasmVm) -> u32 {
    ptr.as_ref().map_or(0, |vm| vm.cpu.pc)
}

/// Lower 32 bits of total retired instruction cycles.
///
/// # Safety
/// `ptr` must be null or a valid pointer returned by `vm_create`.
#[no_mangle]
pub unsafe extern "C" fn vm_cycles(ptr: *const WasmVm) -> u32 {
    ptr.as_ref().map_or(0, |vm| vm.cpu.cycles as u32)
}

/// Returns `1` if CPU is halted (`ECALL 10` / `EBREAK` / trap), else `0`.
///
/// # Safety
/// `ptr` must be null or a valid pointer returned by `vm_create`.
#[no_mangle]
pub unsafe extern "C" fn vm_halted(ptr: *const WasmVm) -> u32 {
    ptr.as_ref().map_or(1, |vm| u32::from(vm.cpu.halted))
}

/// Index (`0..31`) of the register written by the most recent instruction.
///
/// # Safety
/// `ptr` must be null or a valid pointer returned by `vm_create`.
#[no_mangle]
pub unsafe extern "C" fn vm_last_reg(ptr: *const WasmVm) -> u32 {
    ptr.as_ref().map_or(0, |vm| u32::from(vm.cpu.last_written_reg))
}

/// Pointer to `64 x 64 x 4` RGBA8 MMIO framebuffer.
///
/// # Safety
/// `ptr` must be null or a valid pointer returned by `vm_create`.
#[no_mangle]
pub unsafe extern "C" fn vm_fb_ptr(ptr: *const WasmVm) -> *const u8 {
    match ptr.as_ref() {
        Some(vm) => vm.cpu.bus.fb.as_ptr(),
        None => ptr::null(),
    }
}

/// Pointer to accumulated UART console bytes.
///
/// # Safety
/// `ptr` must be null or a valid pointer returned by `vm_create`.
#[no_mangle]
pub unsafe extern "C" fn vm_uart_ptr(ptr: *const WasmVm) -> *const u8 {
    match ptr.as_ref() {
        Some(vm) => vm.cpu.bus.uart.as_ptr(),
        None => ptr::null(),
    }
}

/// Length of accumulated UART console bytes.
///
/// # Safety
/// `ptr` must be null or a valid pointer returned by `vm_create`.
#[no_mangle]
pub unsafe extern "C" fn vm_uart_len(ptr: *const WasmVm) -> usize {
    ptr.as_ref().map_or(0, |vm| vm.cpu.bus.uart.len())
}

/// Pointer & length for last assemble/status message.
///
/// # Safety
/// `ptr` must be null or a valid pointer returned by `vm_create`.
#[no_mangle]
pub unsafe extern "C" fn vm_status_ptr(ptr: *const WasmVm) -> *const u8 {
    match ptr.as_ref() {
        Some(vm) => vm.status_buf.as_ptr(),
        None => ptr::null(),
    }
}

/// Byte length of the status message buffer.
///
/// # Safety
/// `ptr` must be null or a valid pointer returned by `vm_create`.
#[no_mangle]
pub unsafe extern "C" fn vm_status_len(ptr: *const WasmVm) -> usize {
    ptr.as_ref().map_or(0, |vm| vm.status_buf.len())
}

/// Build a window of disassembled instructions centered around current `pc`,
/// returning its UTF-8 byte length accessible via `vm_disasm_ptr`.
///
/// # Safety
/// `ptr` must be null or a valid pointer returned by `vm_create`.
#[no_mangle]
pub unsafe extern "C" fn vm_refresh_disasm(ptr: *mut WasmVm, lines: usize) -> usize {
    let Some(vm) = ptr.as_mut() else {
        return 0;
    };
    let count = lines.clamp(4, 32);
    let half = (count / 2) as u32;
    let start_pc = vm.cpu.pc.saturating_sub(half * 4) & !3;
    let mut text = String::with_capacity(count * 40);

    for i in 0..count {
        let addr = start_pc.wrapping_add((i as u32) * 4);
        if (addr as usize) + 4 > vm.cpu.bus.ram.len() {
            break;
        }
        let a = addr as usize;
        let word = u32::from_le_bytes([
            vm.cpu.bus.ram[a],
            vm.cpu.bus.ram[a + 1],
            vm.cpu.bus.ram[a + 2],
            vm.cpu.bus.ram[a + 3],
        ]);
        let marker = if addr == vm.cpu.pc { "▶" } else { " " };
        let mn = disassemble(word, addr);
        let _ = writeln!(text, "{marker} 0x{addr:04x}  {word:08x}  {mn}");
    }

    vm.disasm_buf = text.into_bytes();
    vm.disasm_buf.len()
}

/// Pointer to UTF-8 disassembly window populated by `vm_refresh_disasm`.
///
/// # Safety
/// `ptr` must be null or a valid pointer returned by `vm_create`.
#[no_mangle]
pub unsafe extern "C" fn vm_disasm_ptr(ptr: *const WasmVm) -> *const u8 {
    match ptr.as_ref() {
        Some(vm) => vm.disasm_buf.as_ptr(),
        None => ptr::null(),
    }
}

/// Helper used by tests to read a byte slice safely without duplicating pointer logic.
pub fn read_status_slice(vm: &WasmVm) -> &[u8] {
    // SAFETY: slice backed by owned Vec inside `vm`
    unsafe { slice::from_raw_parts(vm.status_buf.as_ptr(), vm.status_buf.len()) }
}

/// Free a VM handle previously allocated with `vm_create`.
///
/// # Safety
/// `ptr` must be null or a valid pointer returned by `vm_create` that has not already been freed.
#[no_mangle]
pub unsafe extern "C" fn vm_destroy(ptr: *mut WasmVm) {
    if !ptr.is_null() {
        drop(Box::from_raw(ptr));
    }
}
