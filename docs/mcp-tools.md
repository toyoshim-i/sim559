---
id: mcp-tools
title: MCP Tools Reference
summary: Complete reference of MCP tools exposed by sim559 via agent-man.
category: guide
---
# MCP Tools Reference

Start the MCP server over stdio (`sim559 mcp`) or HTTP (`sim559 mcp --http 127.0.0.1:8080`).

## Execution & Inspection

- `load_firmware`: Load Intel HEX (file or inline) or raw binary into Code Flash. See [E002 HEX Format](rules/E002-hex-format.md).
- `reset`: Reset CPU/peripherals (`power_on`, `software`, `watchdog`, `pin`).
- `step` / `run`: Step 1..10000 instructions or run by cycles, instructions, or microseconds (`stop_on_halt`).
- `get_state` / `set_register`: Inspect or modify PC, SP, ACC, B, PSW, DPTR0/1, IE, IE_EX, R0..R7.
- `read_memory` / `write_memory`: Access `code`, `iram`, `xram`, or `sfr`.
- `disassemble` / `trace_read`: Disassemble Code Flash or inspect the instruction trace ring buffer.
- `breakpoint`: Manage PC breakpoints and IRAM/XRAM/SFR/GPIO watchpoints.

## Peripherals, Waveforms & Stimuli

- `gpio_state` / `gpio_set_pin`: Inspect port direction/pullup/latch/pin levels and drive external pins.
- `uart_io` / `spi_io` / `adc_set`: Read TX logs, inject RX bytes, configure SPI loopback, and set ADC inputs.
- `usb_control`: Trigger USB Device bus reset/transfers or USB Host attach/responses. See [USB Simulation](usb-simulation.md).
- `vcd_control`: Start/stop/flush VCD recording and query recent signal transitions. See [VCD Waveforms](vcd-waveforms.md).
- `stimulus_load`: Schedule timestamped JSON external events. See [JSON Stimulus Format](stimulus.md).
