---
id: ch559-architecture
title: CH559 Memory, Clocks, and Peripherals
summary: Reference for CH559 SFRs, xSFRs, clock tree, Flash-ROM, and peripheral pin muxing in sim559.
category: guide
---
# CH559 Architecture in sim559

## Memory Spaces

- **Code Flash (`64 KB`)**: `0x0000..=0xEFFF` code flash, `0xF000..=0xF3FF` DataFlash, `0xF400..=0xFFFF` bootloader region.
- **Internal RAM (`256 B`)**: `0x00..=0x7F` direct/indirect, `0x80..=0xFF` indirect/stack only.
- **XDATA (`64 KB`)**: `0x0000..=0x17FF` on-chip xRAM (`6 KB`), `0x2440..=0x244F` / `0x2540..=0x254F` USB xSFRs, `0x2880..=0x288F` LED xSFRs, `0x4000..=0xFFFF` xBUS.

## Clock Tree & Safe Mode

`Fsys` starts at `12 MHz` (`PLL_CFG = 0xD8`, `CLOCK_CFG = 0x98`). Writing `SAFE_MOD (0xA1)` with `0x55` then `0xAA` unlocks `GLOBAL_CFG`, `PLL_CFG`, `CLOCK_CFG`, `SLEEP_CTRL`, and `WAKE_CTRL`. See [E001 Safe Mode](rules/E001-safe-mode.md).

## Peripheral Pin Mapping

- **UART0**: `P3.0/P3.1` (default) or `P0.2/P0.3` (`PIN_FUNC.bUART0_PIN_X`).
- **UART1**: `P2.6/P2.7` or `P4.0/P4.4` (`SER1_IER` pin mode bits).
- **PWM1/PWM2**: `P2.4/P2.5` or `P4.3/P4.5` (`PIN_FUNC.bPWM1_PIN_X`).
- **Timer3 PWM3/CAP3**: `P1.2` or `P4.2` (`PIN_FUNC.bTMR3_PIN_X`).
- **SPI0**: `P1.4-P1.7`, alternate `SCS/SCK` on `P4.6/P4.7` (`P4_CFG.bSPI0_PIN_X`).
