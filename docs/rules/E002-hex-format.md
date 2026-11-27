---
id: E002
title: Invalid Intel HEX Format (E002)
summary: Firmware HEX loading failed due to malformed record syntax, length, or checksum.
category: rule
---
# E002: Invalid Intel HEX Format

`sim559` supports standard Intel HEX records (`00` data, `01` EOF, `02` extended segment, `04` extended linear, `03`/`05` start address).

## Common Causes

- Line missing leading `:`
- Byte count does not match payload length
- Two's-complement checksum byte mismatch
- Non-UTF-8 raw `.bin` file loaded with `format="hex"` (use `format="bin"` or `format="auto"`)
