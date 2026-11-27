---
id: E003
title: Unexpected Execution & CH559 0xA5 Fast Copy (E003)
summary: Diagnosing runaway execution or invalid control-flow jumps in CH559 Code Flash via trace and disassembly.
category: rule
---
# E003: Unexpected Execution & CH559 Opcode `0xA5`

While `0xA5` is reserved/undefined in the generic MCS-51 specification, WCH's CH55X E8051 core implements `0xA5` as the 1-byte, 1-cycle **XRAM fast copy instruction** (`MOVX @DPTR1++, A` — writes `A` to `xdata[DPTR1]` and increments `DPTR1`).

If firmware executes unintended instructions (for example jumping into erased `0xFF` Flash or miscomputing a `MOVX @DPTR1++, A` loop), use the inspection tools below.

## Troubleshooting

1. Inspect recent execution via `trace_read`.
2. Disassemble around `PC` using `disassemble`.
3. Check stack pointer (`SP`) and interrupt vector table (`0x0003 + 8 * int_no`) to ensure an enabled interrupt did not jump to uninitialized Flash.
