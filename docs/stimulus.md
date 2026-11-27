---
id: stimulus
title: Timestamped JSON Stimulus Format
summary: Format for driving GPIO, UART, SPI, ADC, and USB external stimuli at exact times or cycles.
category: guide
---
# Timestamped JSON Stimulus Format

Use stimulus files (`--stimulus` on CLI or `stimulus_load` via MCP) to inject external hardware events during simulation.

## Schema

Each entry in `events` specifies a timestamp (`time_ns`, `time_us`, `time_ms`, or `cycle`) and an event `type`:

```json
{
  "events": [
    { "time_us": 10.0, "type": "set_pin", "port": 3, "pin": 2, "state": "low" },
    { "time_us": 25.0, "type": "set_pin", "port": 3, "pin": 2, "state": "high" },
    { "time_us": 50.0, "type": "uart_rx", "uart": 0, "data": "hello\n" },
    { "time_us": 60.0, "type": "set_adc", "channel": 0, "mv": 1650 },
    { "cycle": 1000, "type": "usb_bus_reset" }
  ]
}
```

## Supported Event Types

- `set_pin`: `port` (0-5), `pin` (0-7), `state` (`high`, `low`, `floating`)
- `uart_rx`: `uart` (0-1), `data` (UTF-8) or `hex`
- `spi_rx`: `spi` (0-1), `bytes` (array of byte values)
- `set_adc`: `channel` (0-7), `value` (0-2047) or `mv` (0-3300)
- `usb_bus_reset`, `usb_suspend` (`suspended`), `usb_device_transfer` (`token`, `ep`, `hex`), `usb_host_attach` (`port`, `attached`, `low_speed`), `usb_host_response` (`handshake`, `hex`)

See also [USB Simulation](usb-simulation.md).
