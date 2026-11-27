---
id: vcd-waveforms
title: VCD Waveform Output
summary: How to record and inspect IEEE 1364 VCD waveform dumps from GPIO, timers, UART, SPI, and USB.
category: guide
---
# VCD Waveform Output

`sim559` outputs standard IEEE 1364 Value Change Dump (`.vcd`) files with `1ns` timescale and delta compression, viewable in GTKWave, Surfer, or PulseView, and also queryable via MCP `vcd_control`.

## Signal Groups

- `sys`: `sys.pc[15:0]`, `sys.irq_active`, `sys.irq_num[3:0]`, `sys.safe_mode`
- `gpio`: `gpio.p{0..5}.port[7:0]` and individual pins `gpio.p{0..5}.p{port}_{pin}` (`0`, `1`, `z`)
- `timers`: `timers.t0_ovf`, `t1_ovf`, `t2_ovf`, `t3_ovf`, `pwm1`, `pwm2`, `pwm3`
- `uart`: `uart.uart0_tx`, `uart0_rx`, `uart1_tx`, `uart1_rx`
- `spi`: `spi.spi0_sck`, `spi0_mosi`, `spi0_miso`, `spi1_sck`, `spi1_mosi`, `spi1_miso`
- `usb`: `usb.usb_bus_rst`, `usb_transfer`, `usb_h0_attach`, `usb_h1_attach`

## CLI Usage

```sh
sim559 run firmware.ihx --time-us 500 --vcd trace.vcd --vcd-signals gpio,uart,timers
```

In MCP mode, use `vcd_control` (`start`, `stop`, `flush`, `status`, `transitions`) documented in [MCP Tools](mcp-tools.md).
