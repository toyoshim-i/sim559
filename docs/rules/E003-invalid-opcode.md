---
id: E003
title: Undefined 8051 Opcode 0xA5 (E003)
summary: CPU encountered undefined MCS-51 opcode 0xA5, often caused by executing erased Flash (0xFF) or misaligned jump.
category: rule
---
# E003: Undefined Opcode 0xA5

Opcode `0xA5` is reserved/undefined in the MCS-51 / E8051 instruction set.

## Troubleshooting

1. Inspect recent execution via `trace_read`.
2. Disassemble around `PC` using `disassemble`.
3. Check stack pointer (`SP`) and interrupt vector table (`0x0003 + 8 * int_no`) to ensure an enabled interrupt did not jump to uninitialized Flash.
