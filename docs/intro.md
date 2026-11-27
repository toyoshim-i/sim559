---
id: intro
title: sim559 Introduction
summary: Overview of the sim559 CH559 microcontroller simulator, VCD waveforms, and MCP interface.
category: guide
---
# sim559 Introduction

`sim559` is a cycle-level WCH CH559 (enhanced E8051) microcontroller simulator with IEEE 1364 VCD waveform tracing, timestamped JSON external stimulus playback, and an embedded `agent-man` MCP server for interactive debugging.

## Key Capabilities

- **E8051 Core**: Full 256-opcode MCS-51 implementation, Dual DPTR (`DPS`, `bDPTR_AUTO_INC`), Safe Mode (`0x55` / `0xAA`), PLL clock scaling (`12 MHz` default up to `48-56 MHz`), and 14-source 2-level priority interrupts.
- **CH559 Peripherals**: GPIO (`P0`-`P5`), Timers 0-3, PWM1-3, UART0/1, SPI0/1, 10/11-bit ADC, Watchdog, Flash-ROM/DataFlash, and USB Host/Device controller.
- **Debugging & Waveforms**: See [VCD Waveforms](vcd-waveforms.md), [JSON Stimulus Format](stimulus.md), and [MCP Tools](mcp-tools.md).
- **Architecture & Diagnostics**: See [CH559 Architecture](ch559-architecture.md) and [USB Simulation](usb-simulation.md).
