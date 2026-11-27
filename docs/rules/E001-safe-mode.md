---
id: E001
title: Safe Mode Protection (E001)
summary: Protected CH559 SFRs require unlocking SAFE_MOD with 0x55 then 0xAA before writing.
category: rule
---
# E001: Safe Mode Protection

On the CH559, writes to `GLOBAL_CFG (0xB1)`, `PLL_CFG (0xB2)`, `CLOCK_CFG (0xB3)`, `SLEEP_CTRL (0xEA)`, and `WAKE_CTRL (0xEB)` are ignored unless Safe Mode is active.

## How to Unlock

Write `0x55` followed by `0xAA` to `SAFE_MOD (0xA1)`:

```c
SAFE_MOD = 0x55;
SAFE_MOD = 0xAA;
CLOCK_CFG = (CLOCK_CFG & ~MASK_SYS_CK_DIV) | 6;
SAFE_MOD = 0x00;
```

Safe Mode remains active for up to 64 clock cycles or until `0x00` is written to `SAFE_MOD`.
