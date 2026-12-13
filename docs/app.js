/**
 * rv32-forge WebAssembly Bridge & Interactive RISC-V CPU Studio
 * Loads pure-Rust compiled `rv32_forge.wasm` with zero bundler dependencies.
 */

const ABI_NAMES = [
  "zero", "ra", "sp", "gp", "tp", "t0", "t1", "t2",
  "s0", "s1", "a0", "a1", "a2", "a3", "a4", "a5",
  "a6", "a7", "s2", "s3", "s4", "s5", "s6", "s7",
  "s8", "s9", "s10", "s11", "t3", "t4", "t5", "t6",
];

const DEMO_META = [
  { idx: 0, title: "🌌 Mandelbrot 分形", subtitle: "纯 RV32IM MUL 定点分形" },
  { idx: 1, title: "🌈 等离子波着色器", subtitle: "实时 60fps 显存动画" },
  { idx: 2, title: "🧬 康威生命游戏", subtitle: "64×64 环形元胞自动机" },
  { idx: 3, title: "🔢 埃氏筛素数星图", subtitle: "4096 素数 + 斐波那契" },
];

const decoder = new TextDecoder("utf-8");
const encoder = new TextEncoder();

const demoBar = document.getElementById("demo-bar");
const editor = document.getElementById("asm-editor");
const asmStatus = document.getElementById("asm-status");
const uartOut = document.getElementById("uart-out");
const disasmView = document.getElementById("disasm-view");
const regsGrid = document.getElementById("regs-grid");
const speedSelect = document.getElementById("speed-select");

const telePc = document.getElementById("tele-pc");
const teleCycles = document.getElementById("tele-cycles");
const teleState = document.getElementById("tele-state");

const assembleBtn = document.getElementById("assemble-btn");
const runBtn = document.getElementById("run-btn");
const stepBtn = document.getElementById("step-btn");
const resetBtn = document.getElementById("reset-btn");
const snapBtn = document.getElementById("snap-btn");

const fbCanvas = document.getElementById("fb-canvas");
const fbCtx = fbCanvas.getContext("2d");

const state = {
  wasm: null,
  vm: 0,
  running: false,
  activeDemo: 0,
  regCells: [],
};

function readWasmString(ptr, len) {
  if (!ptr || !len) return "";
  return decoder.decode(new Uint8Array(state.wasm.memory.buffer, ptr, len));
}

function buildRegGrid() {
  regsGrid.innerHTML = "";
  state.regCells = [];
  for (let i = 0; i < 32; i++) {
    const cell = document.createElement("div");
    cell.className = "reg-cell";
    cell.innerHTML = `<span class="reg-name">${ABI_NAMES[i]}</span><span class="reg-val">00000000</span>`;
    regsGrid.appendChild(cell);
    state.regCells.push(cell);
  }
}

function buildDemoBar() {
  for (const d of DEMO_META) {
    const btn = document.createElement("button");
    btn.type = "button";
    btn.className = "demo-btn";
    btn.dataset.idx = String(d.idx);
    btn.innerHTML = `<strong>${d.title}</strong><span>${d.subtitle}</span>`;
    btn.addEventListener("click", () => loadDemo(d.idx, true));
    demoBar.appendChild(btn);
  }
}

function refreshUI() {
  if (!state.wasm || !state.vm) return;
  const w = state.wasm;
  const vm = state.vm;

  // 1. Copy 64x64 RGBA8 framebuffer directly out of Rust WASM linear memory
  const fbPtr = w.vm_fb_ptr(vm);
  const fbBytes = new Uint8ClampedArray(w.memory.buffer, fbPtr, 64 * 64 * 4);
  const img = fbCtx.createImageData(64, 64);
  img.data.set(fbBytes);
  fbCtx.putImageData(img, 0, 0);

  // 2. Telemetry
  const pc = w.vm_pc(vm);
  const cycles = w.vm_cycles(vm) >>> 0;
  const halted = w.vm_halted(vm) !== 0;
  telePc.textContent = `0x${pc.toString(16).padStart(4, "0")}`;
  teleCycles.textContent = cycles.toLocaleString();
  if (halted) {
    teleState.textContent = "HALTED";
    state.running = false;
    runBtn.textContent = "▶ 运行";
  } else {
    teleState.textContent = state.running ? "RUNNING" : "PAUSED";
    runBtn.textContent = state.running ? "⏸ 暂停" : "▶ 运行";
  }

  // 3. Registers (x0..x31)
  const regsPtr = w.vm_regs_ptr(vm);
  const regs = new Uint32Array(w.memory.buffer, regsPtr, 32);
  const hot = w.vm_last_reg(vm);
  for (let i = 0; i < 32; i++) {
    const cell = state.regCells[i];
    cell.classList.toggle("hot", i !== 0 && i === hot);
    cell.lastElementChild.textContent = regs[i].toString(16).padStart(8, "0");
  }

  // 4. UART output
  const uLen = w.vm_uart_len(vm);
  const uPtr = w.vm_uart_ptr(vm);
  uartOut.textContent = readWasmString(uPtr, uLen) || "(等待 RISC-V 程序通过 ECALL 或 0x10000000 输出串口字符…)";

  // 5. Live Disassembly around PC
  const dLen = w.vm_refresh_disasm(vm, 10);
  const dPtr = w.vm_disasm_ptr(vm);
  disasmView.textContent = readWasmString(dPtr, dLen);
}

function assembleAndFlash(autoRun = true) {
  if (!state.wasm || !state.vm) return false;
  const w = state.wasm;
  const vm = state.vm;
  const utf8 = encoder.encode(editor.value);
  const dstPtr = w.vm_alloc_source(vm, utf8.length);
  new Uint8Array(w.memory.buffer, dstPtr, utf8.length).set(utf8);

  const ok = w.vm_assemble_and_load(vm) === 1;
  const sLen = w.vm_status_len(vm);
  const sPtr = w.vm_status_ptr(vm);
  const msg = readWasmString(sPtr, sLen);

  asmStatus.textContent = msg;
  asmStatus.classList.toggle("error", !ok);
  state.running = ok && autoRun;
  refreshUI();
  return ok;
}

function loadDemo(idx, autoRun = true) {
  if (!state.wasm || !state.vm) return;
  state.activeDemo = idx;
  const len = state.wasm.vm_load_demo_source(state.vm, idx);
  const ptr = state.wasm.vm_source_ptr(state.vm);
  editor.value = readWasmString(ptr, len);
  document.querySelectorAll(".demo-btn").forEach((el) => {
    el.classList.toggle("active", Number(el.dataset.idx) === idx);
  });
  assembleAndFlash(autoRun);
}

assembleBtn.addEventListener("click", () => assembleAndFlash(true));

runBtn.addEventListener("click", () => {
  if (!state.wasm || !state.vm) return;
  if (state.wasm.vm_halted(state.vm) !== 0) {
    assembleAndFlash(true);
    return;
  }
  state.running = !state.running;
  refreshUI();
});

stepBtn.addEventListener("click", () => {
  if (!state.wasm || !state.vm) return;
  state.running = false;
  state.wasm.vm_run(state.vm, 1);
  refreshUI();
});

resetBtn.addEventListener("click", () => assembleAndFlash(false));

snapBtn.addEventListener("click", () => {
  const out = document.createElement("canvas");
  out.width = 512;
  out.height = 512;
  const octx = out.getContext("2d");
  octx.imageSmoothingEnabled = false;
  octx.drawImage(fbCanvas, 0, 0, 512, 512);
  const a = document.createElement("a");
  a.download = `rv32-forge-fb-demo${state.activeDemo}.png`;
  a.href = out.toDataURL("image/png");
  a.click();
});

function tick() {
  if (state.wasm && state.vm && state.running) {
    const budget = Number(speedSelect.value) || 45000;
    state.wasm.vm_run(state.vm, budget);
    refreshUI();
  }
  requestAnimationFrame(tick);
}

async function init() {
  buildRegGrid();
  buildDemoBar();
  const resp = await fetch("./rv32_forge.wasm");
  if (!resp.ok) throw new Error(`HTTP ${resp.status} loading rv32_forge.wasm`);
  let inst;
  if (WebAssembly.instantiateStreaming) {
    try {
      inst = await WebAssembly.instantiateStreaming(resp.clone(), {});
    } catch {
      inst = await WebAssembly.instantiate(await resp.arrayBuffer(), {});
    }
  } else {
    inst = await WebAssembly.instantiate(await resp.arrayBuffer(), {});
  }
  state.wasm = inst.instance.exports;
  state.vm = state.wasm.vm_create();
  loadDemo(0, true);
  requestAnimationFrame(tick);
}

init().catch((err) => {
  teleState.textContent = "WASM ERROR";
  asmStatus.textContent = `加载 rv32_forge.wasm 失败: ${err.message}`;
  asmStatus.classList.add("error");
});
