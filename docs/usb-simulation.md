---
id: usb-simulation
title: USB Host and Device Simulation
summary: How sim559 models CH559 USB Device DMA endpoints and USB Host root-hub transactions.
category: guide
---
# USB Host and Device Simulation

`sim559` implements the CH559 USB SIE register and DMA model (`0xD1..=0xE7` SFRs and big-endian `0x2446..=0x244F` xSFRs).

## Device Mode (`USB_CTRL.bUC_HOST_MODE = 0`)

- Use `usb_control(action="bus_reset")` to raise `UIF_BUS_RST` and `INT_NO_USB`.
- Use `usb_control(action="device_transfer", token="setup"|"in"|"out", ep=0..4, hex=...)` to perform transactions against firmware's `UEPn_DMA` xRAM buffers and `UEPn_CTRL` handshake settings (`ACK`/`NAK`/`STALL`), triggering `UIF_TRANSFER` and auto-toggling when `bUEP_AUTO_TOG` is set.

## Host Mode (`USB_CTRL.bUC_HOST_MODE = 1`)

- Use `usb_control(action="host_attach", port=0|1, attached=true, low_speed=false)` to simulate device plug/unplug (`USB_HUB_ST`, `UIF_DETECT`).
- Queue device responses with `usb_control(action="host_queue_response", handshake="ack"|"nak"|"stall", hex=...)`.
- When firmware writes `UH_EP_PID` (`0xD5`), `sim559` executes the DMA transfer after realistic bus latency (64 cycles), fills `UH_RX_DMA`, sets `USB_RX_LEN` and `USB_INT_ST`, and asserts `UIF_TRANSFER`.
