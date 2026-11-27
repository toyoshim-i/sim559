# sim559

Cycle-accurate WCH **CH559** (`E8051` 1T) microcontroller simulator written in Rust, featuring **IEEE 1364 VCD** waveform output, timestamped JSON external stimulus playback, and an embedded [`agent-man`](https://github.com/toyoshim-i/agent-man) MCP server for interactive debugging.

## Features

- **WCH CH55X Official 1T Core Timing**
  - Full 256-opcode E8051 CPU core running at `Fsys` (`12 MHz` power-on default up to `48 MHz` / `56 MHz` via `SAFE_MOD`, `PLL_CFG`, `CLOCK_CFG`, and dual `DPTR0`/`DPTR1` with `XBUS_AUX` auto-increment).
  - Cycle model implementing WCH's `CH55X 汇编指令说明`: non-jump instructions execute in their byte length (including `1T` `MOVX`, `MUL AB`, `DIV AB`, and WCH's `0xA5` `MOVX @DPTR1++, A` fast copy), not-taken branches take their byte length, and taken branches/calls/returns/`MOVC` include base + odd-address fetch/target penalties (`+1T`/`+2T`).
  - Hardware 4-level interrupt controller (14 sources) with 1-instruction inhibit after `RETI` and `IE`/`IP`/`IE_EX`/`IP_EX` writes.
- **1T Peripheral, Stimulus & VCD Stepping**
  - Peripherals, timestamped JSON stimuli, GPIO watchpoints, and VCD transitions advance 1 clock cycle at a time with drift-free Bresenham picosecond accounting and final-cycle GPIO register writeback commit.
  - Built-in CH559 peripherals: GPIO (`P0`–`P5`, open-drain/push-pull/pull-up/alt-func muxing, edge interrupts), Timers `0`–`3` / `PWM1`–`PWM3` / `CAP1`–`CAP3`, `UART0` (with Timer1/Timer2 16x baud divisor) & `UART1` (16550-style FIFO), `SPI0` & `SPI1`, `ADC` (manual/auto/DMA), Watchdog, Code/Data Flash-ROM erase/program, and `USB` Device/Host DMA controller.
- **IEEE 1364 VCD & JSON External Stimuli**
  - Allocation-free change-only VCD recorder covering `sys`, `gpio`, `timers`, `uart`, `spi`, and `usb` signal groups (`1ns` timescale, monotonic across resets).
  - External stimulus JSON player (`time_ns`, `time_us`, `time_ms`, or `cycle`) for driving GPIO pins, UART/SPI RX, ADC inputs, and USB transfers/root-hub attach events.
- **Embedded `agent-man` MCP Server & Guides**
  - Exposes 21 MCP tools (19 simulator control/inspection/waveform tools + `doc_list` and `doc_read`) over `stdio` or HTTP, plus embedded CLI manuals (`guide`, `explain`).

## Quick Start

```bash
# Build
cargo build --release

# Run a firmware image (.hex, .ihx, or .bin) with VCD tracing
cargo run --release -- run firmware.ihx --time-us 50000 --vcd trace.vcd --uart0-stdout

# Disassemble firmware
cargo run --release -- disasm firmware.ihx --addr 0 --count 32

# Browse built-in documentation & error explanations
cargo run --release -- guide
cargo run --release -- explain E001

# Start the MCP server (stdio, or add --http 127.0.0.1:8080)
cargo run --release -- mcp

# Run clippy and all tests
cargo clippy --all-targets -- -D warnings && cargo test --no-fail-fast
```
