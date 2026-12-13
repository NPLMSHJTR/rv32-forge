//! Built-in authentic RV32IM RISC-V Assembly Programs compiled and executed live by `rv32-forge`.

pub struct DemoProgram {
    pub id: &'static str,
    pub title: &'static str,
    pub subtitle: &'static str,
    pub source: &'static str,
}

pub const DEMOS: [DemoProgram; 4] = [
    DemoProgram {
        id: "mandelbrot",
        title: "🌌 Mandelbrot 分形 (RV32IM)",
        subtitle: "纯 RISC-V MUL 定点 Q10 复数迭代，逐像素写入 0x20000000 显存",
        source: r#"# RV32IM Fixed-Point (Q10: 1024 = 1.0) Mandelbrot Fractal Renderer
# Draws directly to 64x64 RGBA MMIO Framebuffer at 0x20000000
# and prints completion telemetry via ECALL UART.

    li s0, 0x20000000      # s0 = MMIO framebuffer pointer
    li s1, 0               # s1 = py (0..63)
    li s2, 64              # s2 = resolution (64)
    li s3, 28              # s3 = max iterations
    li s4, 4194304         # s4 = 4.0 in Q20 (4 * 1024 * 1024)

    la a0, msg_start
    li a7, 4
    ecall

row_loop:
    bge s1, s2, done_render
    # cy = (py - 32) * 38  (maps [0..63] -> [-1.19 .. +1.19] in Q10)
    addi t0, s1, -32
    li t1, 38
    mul s5, t0, t1         # s5 = cy

    li s6, 0               # s6 = px (0..63)
col_loop:
    bge s6, s2, next_row
    # cx = (px - 44) * 44  (maps [0..63] -> [-1.89 .. +0.82] in Q10)
    addi t0, s6, -44
    li t1, 44
    mul s7, t0, t1         # s7 = cx

    li t2, 0               # zx = 0
    li t3, 0               # zy = 0
    li t4, 0               # iter = 0

iter_loop:
    bge t4, s3, in_set
    mul t5, t2, t2         # zx^2 (Q20)
    mul t6, t3, t3         # zy^2 (Q20)
    add a1, t5, t6         # |z|^2 (Q20)
    bgt a1, s4, escaped

    # zy_new = (2 * zx * zy) >> 10 + cy
    mul a2, t2, t3
    srai a2, a2, 9
    add a2, a2, s5

    # zx_new = (zx^2 - zy^2) >> 10 + cx
    sub a3, t5, t6
    srai a3, a3, 10
    add t2, a3, s7
    mv t3, a2

    addi t4, t4, 1
    j iter_loop

in_set:
    li a4, 0xFF140805      # Deep obsidian core (AABBGGRR)
    j write_px

escaped:
    # Vibrant cosmic palette derived directly from escape iteration t4
    slli a5, t4, 3         # R = (iter * 8) & 0xFF
    addi a5, a5, 24
    andi a5, a5, 0xFF

    li t0, 14
    mul a6, t4, t0         # G = (iter * 14) & 0xFF
    andi a6, a6, 0xFF
    slli a6, a6, 8

    li t0, 22
    mul a4, t4, t0         # B = (iter * 22 + 90) & 0xFF
    addi a4, a4, 90
    andi a4, a4, 0xFF
    slli a4, a4, 16

    or a4, a4, a6
    or a4, a4, a5
    li t0, 0xFF000000
    or a4, a4, t0

write_px:
    sw a4, 0(s0)
    addi s0, s0, 4
    addi s6, s6, 1
    j col_loop

next_row:
    addi s1, s1, 1
    j row_loop

done_render:
    la a0, msg_done
    li a7, 4
    ecall

    li t0, 0x30000000      # Read hardware cycle counter MMIO
    lw a0, 0(t0)
    li a7, 1
    ecall

    la a0, msg_cycles
    li a7, 4
    ecall
    li a7, 10
    ecall

.data
msg_start:  .asciz "[RV32IM] Rendering 64x64 Q10 Mandelbrot fractal...\n"
msg_done:   .asciz "[RV32IM] Complete! Hardware cycles: "
msg_cycles: .asciz "\n"
"#,
    },
    DemoProgram {
        id: "plasma",
        title: "🌈 实时等离子波着色器",
        subtitle: "读取 0x30000000 周期计数器 + 正弦查表，在 RISC-V 上跑实时动画",
        source: r#"# RV32IM Real-Time Animated Plasma Shader
# Reads hardware cycle counter (0x30000000) and evaluates 3-wave interference
# using a 64-entry sine LUT in RAM, streaming pixels to 0x20000000 forever.

    la a0, msg_boot
    li a7, 4
    ecall

    la s8, sin_lut         # s8 = pointer to 64-byte sine LUT
    li s9, 0               # s9 = frame phase counter

frame_loop:
    li s0, 0x20000000      # Framebuffer base
    li s1, 0               # y = 0
    li s2, 64              # size = 64
    addi s9, s9, 2         # advance animation phase

y_loop:
    bge s1, s2, frame_loop
    li s3, 0               # x = 0

x_loop:
    bge s3, s2, next_y

    # Wave 1: sin((x * 2 + phase) & 63)
    slli t0, s3, 1
    add t0, t0, s9
    andi t0, t0, 63
    add t1, s8, t0
    lbu a1, 0(t1)

    # Wave 2: sin((y * 2 - phase) & 63)
    slli t0, s1, 1
    sub t0, t0, s9
    andi t0, t0, 63
    add t1, s8, t0
    lbu a2, 0(t1)

    # Wave 3: sin(((x + y) * 2 + phase) & 63)
    add t0, s3, s1
    slli t0, t0, 1
    add t0, t0, s9
    andi t0, t0, 63
    add t1, s8, t0
    lbu a3, 0(t1)

    # Combine waves -> RGB channels via shifted phase lookup
    add t2, a1, a2
    add t2, t2, a3
    srli t2, t2, 2         # t2 in 0..191

    andi t3, t2, 63
    add t1, s8, t3
    lbu a4, 0(t1)          # R

    addi t3, t2, 21
    andi t3, t3, 63
    add t1, s8, t3
    lbu a5, 0(t1)          # G

    addi t3, t2, 42
    andi t3, t3, 63
    add t1, s8, t3
    lbu a6, 0(t1)          # B

    slli a5, a5, 8
    slli a6, a6, 16
    or a4, a4, a5
    or a4, a4, a6
    li t0, 0xFF000000
    or a4, a4, t0

    sw a4, 0(s0)
    addi s0, s0, 4
    addi s3, s3, 1
    j x_loop

next_y:
    addi s1, s1, 1
    j y_loop

.data
msg_boot: .asciz "[RV32IM] Streaming live plasma wave shader to 0x20000000...\n"
sin_lut:
    .byte 128,140,152,165,176,188,198,208,218,226,234,240,245,249,252,254
    .byte 255,254,252,249,245,240,234,226,218,208,198,188,176,165,152,140
    .byte 128,115,103, 90, 79, 67, 57, 47, 37, 29, 21, 15, 10,  6,  3,  1
    .byte   0,  1,  3,  6, 10, 15, 21, 29, 37, 47, 57, 67, 79, 90,103,115
"#,
    },
    DemoProgram {
        id: "life",
        title: "🧬 康威生命游戏 (B3/S23)",
        subtitle: "双缓冲环形元胞自动机在 64KB RAM 内演化滑翔机与脉冲星",
        source: r#"# RV32IM Conway's Game of Life on 64x64 Torus
# RAM Buffer A: 0x4000 (4096 bytes), Buffer B: 0x5000 (4096 bytes)
# Hardware RNG (0x30000004) seeds a dense primordial soup, then evolves B3/S23 forever.

    la a0, msg_life
    li a7, 4
    ecall

    li s0, 0x4000          # Current generation buffer
    li s1, 0x5000          # Next generation buffer
    li s2, 4096            # 64 * 64 cells
    li s3, 0x30000004      # Hardware XorShift32 PRNG MMIO

    # Seed primordial colony using hardware PRNG (~35% alive)
    li t0, 0
seed_loop:
    bge t0, s2, gen_loop
    lw t1, 0(s3)
    andi t1, t1, 7
    li t2, 3
    slt t3, t1, t2         # 1 if (rng & 7) < 3 else 0
    add t4, s0, t0
    sb t3, 0(t4)
    addi t0, t0, 1
    j seed_loop

gen_loop:
    li s4, 0x20000000      # Framebuffer base
    li s5, 0               # y = 0
    li s6, 64              # dim = 64

ly_loop:
    bge s5, s6, swap_bufs
    addi t0, s5, -1
    andi t0, t0, 63        # ym = (y - 1) & 63
    slli t0, t0, 6         # ym * 64
    slli t1, s5, 6         # yc * 64
    addi t2, s5, 1
    andi t2, t2, 63        # yp = (y + 1) & 63
    slli t2, t2, 6         # yp * 64

    li s7, 0               # x = 0
lx_loop:
    bge s7, s6, next_ly
    addi t3, s7, -1
    andi t3, t3, 63        # xm
    addi t4, s7, 1
    andi t4, t4, 63        # xp

    # Count 8 toroidal Moore neighbors
    li a1, 0
    add a2, t0, t3
    add a2, s0, a2
    lbu a3, 0(a2)
    add a1, a1, a3

    add a2, t0, s7
    add a2, s0, a2
    lbu a3, 0(a2)
    add a1, a1, a3

    add a2, t0, t4
    add a2, s0, a2
    lbu a3, 0(a2)
    add a1, a1, a3

    add a2, t1, t3
    add a2, s0, a2
    lbu a3, 0(a2)
    add a1, a1, a3

    add a2, t1, t4
    add a2, s0, a2
    lbu a3, 0(a2)
    add a1, a1, a3

    add a2, t2, t3
    add a2, s0, a2
    lbu a3, 0(a2)
    add a1, a1, a3

    add a2, t2, s7
    add a2, s0, a2
    lbu a3, 0(a2)
    add a1, a1, a3

    add a2, t2, t4
    add a2, s0, a2
    lbu a3, 0(a2)
    add a1, a1, a3

    add a4, t1, s7
    add a5, s0, a4
    lbu a6, 0(a5)          # center alive?

    # Rule B3/S23: alive = (n == 3) || (center && n == 2)
    li t5, 3
    beq a1, t5, cell_alive
    beqz a6, cell_dead
    li t5, 2
    beq a1, t5, cell_alive

cell_dead:
    li t6, 0
    li a7, 0xFF160C07      # Dark indigo background
    j store_cell

cell_alive:
    li t6, 1
    li a7, 0xFFE6F538      # Bioluminescent cyan (AABBGGRR)

store_cell:
    add a5, s1, a4
    sb t6, 0(a5)
    sw a7, 0(s4)
    addi s4, s4, 4
    addi s7, s7, 1
    j lx_loop

next_ly:
    addi s5, s5, 1
    j ly_loop

swap_bufs:
    mv t0, s0
    mv s0, s1
    mv s1, t0
    j gen_loop

.data
msg_life: .asciz "[RV32IM] Booting 64x64 toroidal Conway's Game of Life (B3/S23)...\n"
"#,
    },
    DemoProgram {
        id: "primes",
        title: "🔢 埃氏筛素数矩阵 + 斐波那契",
        subtitle: "在 RV32IM 上筛出 4,096 以内全部素数并绘成素数星图，同时串口输出",
        source: r#"# RV32IM Sieve of Eratosthenes (N = 4096) + Prime Star Map + Fibonacci UART
# Marks every prime p < 4096 as a glowing gold pixel on the 64x64 MMIO display!

    la a0, msg_hdr
    li a7, 4
    ecall

    li s0, 0x4000          # Sieve byte array (0 = prime, 1 = composite)
    li s1, 4096
    li t0, 1
    sb t0, 0(s0)           # 0 is not prime
    sb t0, 1(s0)           # 1 is not prime

    li s2, 2               # p = 2
sieve_outer:
    mul t1, s2, s2
    bge t1, s1, sieve_done
    add t2, s0, s2
    lbu t3, 0(t2)
    bnez t3, next_p

    mv t4, t1              # m = p * p
mark_loop:
    bge t4, s1, next_p
    add t5, s0, t4
    li t6, 1
    sb t6, 0(t5)
    add t4, t4, s2
    j mark_loop

next_p:
    addi s2, s2, 1
    j sieve_outer

sieve_done:
    # Paint 64x64 prime constellation onto framebuffer & count total primes
    li s3, 0x20000000
    li s4, 0               # prime count
    li t0, 0               # n = 0
draw_loop:
    bge t0, s1, print_stats
    add t1, s0, t0
    lbu t2, 0(t1)
    bnez t2, is_comp

    # Prime! Glow golden-cyan
    addi s4, s4, 1
    li t3, 0xFF38D8FF      # Bright gold (AABBGGRR)
    j put_px

is_comp:
    li t3, 0xFF1C100B      # Deep slate

put_px:
    sw t3, 0(s3)
    addi s3, s3, 4
    addi t0, t0, 1
    j draw_loop

print_stats:
    la a0, msg_cnt
    li a7, 4
    ecall
    mv a0, s4
    li a7, 1
    ecall

    la a0, msg_fib
    li a7, 4
    ecall

    # Compute & print first 14 Fibonacci numbers via ECALL
    li s5, 0               # a
    li s6, 1               # b
    li s7, 14              # count
fib_loop:
    beqz s7, finish
    mv a0, s5
    li a7, 1
    ecall
    li a0, 32              # space
    li a7, 11
    ecall
    add t0, s5, s6
    mv s5, s6
    mv s6, t0
    addi s7, s7, -1
    j fib_loop

finish:
    li a0, 10              # newline
    li a7, 11
    ecall
    li a7, 10              # exit
    ecall

.data
msg_hdr: .asciz "[RV32IM] Sieve of Eratosthenes (0..4095) -> 64x64 Prime Map\n"
msg_cnt: .asciz "Primes < 4096 found: "
msg_fib: .asciz "\nFibonacci(0..13): "
"#,
    },
];
