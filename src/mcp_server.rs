use crate::cpu::ResetKind;
use crate::disasm::disassemble_one;
use crate::loader::{decode_hex_bytes, FirmwareFormat};
use crate::peripherals::gpio::PinDrive;
use crate::peripherals::usb::UsbToken;
use crate::sim::{RunConfig, Simulator, WatchpointTarget};
use agent_man::mcp::{ParamType, Tool, ToolResult};
use agent_man::{CategoryConfig, DocEngine};
use serde_json::json;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

const EMBEDDED_DOCS: &[(&str, &str)] = &include!(concat!(env!("OUT_DIR"), "/agent_man_pages.rs"));

fn json_ok(val: serde_json::Value) -> agent_man::mcp::HandlerResult<ToolResult> {
    ToolResult::text(serde_json::to_string_pretty(&val).unwrap_or_else(|_| "{}".to_string())).into()
}

fn err_res(msg: impl Into<String>) -> agent_man::mcp::HandlerResult<ToolResult> {
    ToolResult::error(msg).into()
}

fn lock_sim(sim: &Mutex<Simulator>) -> std::sync::MutexGuard<'_, Simulator> {
    sim.lock().unwrap_or_else(|e| e.into_inner())
}

fn parse_u16_arg(args: &serde_json::Value, key: &str) -> Result<Option<u16>, String> {
    match args.get(key) {
        None | Some(serde_json::Value::Null) => Ok(None),
        Some(serde_json::Value::Number(n)) => n
            .as_u64()
            .and_then(|v| u16::try_from(v).ok())
            .map(Some)
            .ok_or_else(|| format!("Invalid u16 for '{key}'")),
        Some(serde_json::Value::String(s)) => {
            let trimmed = s.trim();
            let v = if let Some(hex) = trimmed.strip_prefix("0x").or_else(|| trimmed.strip_prefix("0X")) {
                u16::from_str_radix(hex, 16)
            } else {
                trimmed.parse::<u16>()
            };
            v.map(Some).map_err(|_| format!("Invalid u16 string '{s}' for '{key}'"))
        }
        _ => Err(format!("Expected integer or hex string for '{key}'")),
    }
}

pub fn create_doc_engine() -> DocEngine {
    let mut engine = DocEngine::new("sim559")
        .with_version(env!("CARGO_PKG_VERSION"))
        .with_subcommands("guide", "explain")
        .with_scheme("sim559")
        .with_categories(vec![
            CategoryConfig::new("guide", "Guides & Reference"),
            CategoryConfig::new("rule", "Diagnostics & Rules"),
        ]);

    engine.add_pages(EMBEDDED_DOCS.iter().copied());
    engine
}

pub fn create_mcp_engine(sim: Arc<Mutex<Simulator>>) -> Result<DocEngine, agent_man::DocError> {
    let mut engine = create_doc_engine();

    // 1. load_firmware
    {
        let sim = Arc::clone(&sim);
        engine.register_tool(
            Tool::builder("load_firmware", "Load Intel HEX (file or inline) or raw binary firmware into CH559 Code Flash")
                .param("path", ParamType::String, "Path to firmware file (.hex, .ihx, .bin)", false)
                .param("hex_content", ParamType::String, "Inline Intel HEX text content", false)
                .param("format", ParamType::Enum(vec!["auto".into(), "hex".into(), "bin".into()]), "Firmware format", false)
                .param("base_addr", ParamType::Integer { min: Some(0), max: Some(65535) }, "Base address for raw binary", false)
                .param("reset", ParamType::Boolean, "Reset MCU after loading (default true)", false)
                .see("E002")
                .example(json!({"path": "firmware.ihx", "format": "hex", "reset": true}))
                .handler(move |args| {
                    let format = FirmwareFormat::from_str_opt(args.get("format").and_then(|v| v.as_str()));
                    let base_addr = args.get("base_addr").and_then(|v| v.as_u64()).unwrap_or(0) as u16;
                    let do_reset = args.get("reset").and_then(|v| v.as_bool()).unwrap_or(true);
                    let mut s = lock_sim(&sim);

                    let res = if let Some(hex_text) = args.get("hex_content").and_then(|v| v.as_str()) {
                        s.load_intel_hex(hex_text, do_reset)
                    } else if let Some(path) = args.get("path").and_then(|v| v.as_str()) {
                        s.load_firmware_file(path, format, base_addr, do_reset)
                    } else {
                        return err_res("Either 'path' or 'hex_content' must be provided");
                    };

                    match res {
                        Ok(img) => json_ok(json!({
                            "loaded": true,
                            "bytes": img.total_bytes,
                            "min_addr": format!("0x{:04X}", img.min_addr),
                            "max_addr": format!("0x{:04X}", img.max_addr),
                            "reset": do_reset,
                            "pc": format!("0x{:04X}", s.cpu.pc),
                        })),
                        Err(e) => err_res(e.to_string()),
                    }
                })
                .build(),
        )?;
    }

    // 2. reset
    {
        let sim = Arc::clone(&sim);
        engine.register_tool(
            Tool::builder("reset", "Reset the CH559 CPU and peripherals")
                .param("kind", ParamType::Enum(vec!["power_on".into(), "software".into(), "watchdog".into(), "pin".into()]), "Reset kind", false)
                .see("mcp-tools")
                .example(json!({"kind": "power_on"}))
                .handler(move |args| {
                    let kind = match ResetKind::from_str_opt(args.get("kind").and_then(|v| v.as_str())) {
                        Some(k) => k,
                        None => return err_res("Invalid reset kind"),
                    };
                    let mut s = lock_sim(&sim);
                    s.reset(kind);
                    json_ok(serde_json::to_value(s.state_snapshot()).unwrap_or_default())
                })
                .build(),
        )?;
    }

    // 3. step
    {
        let sim = Arc::clone(&sim);
        engine.register_tool(
            Tool::builder("step", "Step execution by N instructions (1..=10000)")
                .param("count", ParamType::Integer { min: Some(1), max: Some(10000) }, "Instruction count (default 1)", false)
                .see("mcp-tools")
                .example(json!({"count": 5}))
                .handler(move |args| {
                    let count = args.get("count").and_then(|v| v.as_u64()).unwrap_or(1);
                    let mut s = lock_sim(&sim);
                    let outcome = s.run(RunConfig {
                        max_instructions: Some(count),
                        stop_on_halt: false,
                        ..Default::default()
                    });
                    json_ok(json!({
                        "outcome": outcome,
                        "state": s.state_snapshot(),
                    }))
                })
                .build(),
        )?;
    }

    // 4. run
    {
        let sim = Arc::clone(&sim);
        engine.register_tool(
            Tool::builder("run", "Run simulation until cycle/instruction/time limit, breakpoint, watchpoint, or halt loop")
                .param("max_cycles", ParamType::Integer { min: Some(1), max: Some(100_000_000) }, "Maximum CPU cycles to execute", false)
                .param("max_instructions", ParamType::Integer { min: Some(1), max: Some(100_000_000) }, "Maximum instructions to execute", false)
                .param("duration_us", ParamType::Number, "Simulated duration in microseconds", false)
                .param("stop_on_halt", ParamType::Boolean, "Stop when jumping to self (SJMP $)", false)
                .see("mcp-tools")
                .example(json!({"max_cycles": 1000, "stop_on_halt": true}))
                .handler(move |args| {
                    let max_cycles = args.get("max_cycles").and_then(|v| v.as_u64());
                    let max_instructions = args.get("max_instructions").and_then(|v| v.as_u64());
                    let duration_us = match args.get("duration_us") {
                        Some(v) => match v.as_f64() {
                            Some(d) if d.is_finite() && d > 0.0 && d <= 10_000_000.0 => Some(d),
                            _ => {
                                return err_res(
                                    "'duration_us' must be a finite number in (0, 10_000_000]",
                                )
                            }
                        },
                        None => None,
                    };
                    let stop_on_halt = args.get("stop_on_halt").and_then(|v| v.as_bool()).unwrap_or(true);

                    if max_cycles.is_none() && max_instructions.is_none() && duration_us.is_none() {
                        return err_res("Specify at least one of 'max_cycles', 'max_instructions', or 'duration_us'");
                    }

                    let mut s = lock_sim(&sim);
                    let outcome = s.run(RunConfig {
                        max_cycles,
                        max_instructions,
                        duration_us,
                        stop_on_halt,
                    });
                    json_ok(json!({
                        "outcome": outcome,
                        "state": s.state_snapshot(),
                    }))
                })
                .build(),
        )?;
    }

    // 5. get_state
    {
        let sim = Arc::clone(&sim);
        engine.register_tool(
            Tool::builder("get_state", "Inspect CPU registers, clock frequency, cycles, interrupts, and next instruction")
                .see("mcp-tools")
                .example(json!({}))
                .handler(move |_args| {
                    let s = lock_sim(&sim);
                    json_ok(serde_json::to_value(s.state_snapshot()).unwrap_or_default())
                })
                .build(),
        )?;
    }

    // 6. set_register
    {
        let sim = Arc::clone(&sim);
        engine.register_tool(
            Tool::builder("set_register", "Set a CPU register or interrupt enable register")
                .param(
                    "register",
                    ParamType::Enum(vec![
                        "pc".into(), "sp".into(), "acc".into(), "b".into(), "psw".into(),
                        "dptr".into(), "dptr0".into(), "dptr1".into(), "ie".into(), "ie_ex".into(),
                        "r0".into(), "r1".into(), "r2".into(), "r3".into(), "r4".into(), "r5".into(), "r6".into(), "r7".into(),
                    ]),
                    "Register name",
                    true,
                )
                .param("value", ParamType::Integer { min: Some(0), max: Some(65535) }, "New register value", true)
                .see("mcp-tools")
                .example(json!({"register": "acc", "value": 66}))
                .handler(move |args| {
                    let Some(reg) = args
                        .get("register")
                        .and_then(|v| v.as_str())
                        .map(|s| s.to_ascii_lowercase())
                    else {
                        return err_res("Missing 'register'");
                    };
                    let Some(val) = args.get("value").and_then(|v| v.as_u64()) else {
                        return err_res("Missing 'value'");
                    };
                    let mut s = lock_sim(&sim);
                    match reg.as_str() {
                        "pc" => s.cpu.pc = val as u16,
                        "sp" => s.cpu.sp = val as u8,
                        "acc" => { s.cpu.acc = val as u8; s.cpu.update_parity(); }
                        "b" => s.cpu.b = val as u8,
                        "psw" => { s.cpu.psw = val as u8; s.cpu.update_parity(); }
                        "dptr" => s.cpu.set_active_dptr(val as u16),
                        "dptr0" => s.cpu.dptr[0] = val as u16,
                        "dptr1" => s.cpu.dptr[1] = val as u16,
                        "ie" => s.cpu.ie = val as u8,
                        "ie_ex" => s.cpu.ie_ex = val as u8,
                        _ if reg.starts_with('r') && reg.len() == 2 => {
                            let idx = reg.as_bytes()[1] - b'0';
                            let addr = s.cpu.r_addr(idx);
                            s.memory.write_iram(addr, val as u8);
                        }
                        _ => return err_res(format!("Unknown register '{reg}'")),
                    }
                    s.sample_vcd();
                    json_ok(serde_json::to_value(s.state_snapshot()).unwrap_or_default())
                })
                .build(),
        )?;
    }

    // 7. read_memory
    {
        let sim = Arc::clone(&sim);
        engine.register_tool(
            Tool::builder("read_memory", "Read bytes from code, iram, xram, or sfr memory spaces")
                .param("space", ParamType::Enum(vec!["code".into(), "iram".into(), "xram".into(), "sfr".into()]), "Memory space", true)
                .param("address", ParamType::Integer { min: Some(0), max: Some(65535) }, "Start address", true)
                .param("length", ParamType::Integer { min: Some(1), max: Some(1024) }, "Number of bytes (default 16)", false)
                .see("ch559-architecture")
                .example(json!({"space": "xram", "address": 0, "length": 16}))
                .handler(move |args| {
                    let Some(space) = args.get("space").and_then(|v| v.as_str()) else {
                        return err_res("Missing 'space'");
                    };
                    let Some(addr_u64) = args.get("address").and_then(|v| v.as_u64()) else {
                        return err_res("Missing 'address'");
                    };
                    if space == "sfr" && !(0x80..=0xFF).contains(&addr_u64) {
                        return err_res("SFR address must be in 0x80..=0xFF");
                    }
                    let addr = addr_u64 as u16;
                    let len = args.get("length").and_then(|v| v.as_u64()).unwrap_or(16).min(1024) as usize;
                    let mut s = lock_sim(&sim);
                    let s = &mut *s;
                    let mut bytes = Vec::with_capacity(len);
                    for i in 0..len {
                        let a = addr.wrapping_add(i as u16);
                        let b = match space {
                            "code" => s.memory.read_code(a),
                            "iram" => s.memory.read_iram(a as u8),
                            "xram" => s.peripherals.read_xdata(a, &s.memory),
                            "sfr" => {
                                let sfr_addr = a as u8;
                                if let Some(v) = s.cpu.read_cpu_sfr(sfr_addr) {
                                    v
                                } else {
                                    s.peripherals.read_sfr(sfr_addr, false, &s.memory)
                                }
                            }
                            _ => return err_res(format!("Unknown memory space '{space}'")),
                        };
                        bytes.push(b);
                    }
                    let hex = bytes.iter().map(|b| format!("{b:02X}")).collect::<Vec<_>>().join(" ");
                    json_ok(json!({
                        "space": space,
                        "address": format!("0x{addr:04X}"),
                        "length": bytes.len(),
                        "hex": hex,
                        "bytes": bytes,
                    }))
                })
                .build(),
        )?;
    }

    // 8. write_memory
    {
        let sim = Arc::clone(&sim);
        engine.register_tool(
            Tool::builder("write_memory", "Write hex bytes into code, iram, xram, or sfr memory spaces")
                .param("space", ParamType::Enum(vec!["code".into(), "iram".into(), "xram".into(), "sfr".into()]), "Memory space", true)
                .param("address", ParamType::Integer { min: Some(0), max: Some(65535) }, "Start address", true)
                .param("hex", ParamType::String, "Hex-encoded bytes (e.g. '01 02 FF')", true)
                .see("ch559-architecture")
                .example(json!({"space": "iram", "address": 48, "hex": "DE AD BE EF"}))
                .handler(move |args| {
                    let Some(space) = args.get("space").and_then(|v| v.as_str()) else {
                        return err_res("Missing 'space'");
                    };
                    let Some(addr_u64) = args.get("address").and_then(|v| v.as_u64()) else {
                        return err_res("Missing 'address'");
                    };
                    let Some(hex) = args.get("hex").and_then(|v| v.as_str()) else {
                        return err_res("Missing 'hex'");
                    };
                    let bytes = match decode_hex_bytes(hex) {
                        Ok(b) => b,
                        Err(e) => return err_res(e),
                    };
                    if space == "sfr"
                        && (!(0x80..=0xFF).contains(&addr_u64)
                            || addr_u64 + bytes.len() as u64 > 0x100)
                    {
                        return err_res("SFR write range must lie within 0x80..=0xFF");
                    }
                    let addr = addr_u64 as u16;
                    let mut s = lock_sim(&sim);
                    let s = &mut *s;
                    for (i, &b) in bytes.iter().enumerate() {
                        let a = addr.wrapping_add(i as u16);
                        match space {
                            "code" => s.memory.write_code(a, b),
                            "iram" => s.memory.write_iram(a as u8, b),
                            "xram" => s.peripherals.write_xdata(a, b, &mut s.memory),
                            "sfr" => {
                                let sfr_addr = a as u8;
                                if !s.cpu.write_cpu_sfr(sfr_addr, b) {
                                    s.peripherals.write_sfr(
                                        sfr_addr,
                                        b,
                                        s.cpu.global_cfg,
                                        &mut s.cpu.clock_cfg,
                                        &mut s.memory,
                                    );
                                }
                            }
                            _ => return err_res(format!("Unknown space '{space}'")),
                        }
                    }
                    if s.cpu.sw_reset_pending {
                        s.reset(ResetKind::Software);
                    }
                    s.sample_vcd();
                    json_ok(json!({"written": bytes.len(), "space": space, "address": format!("0x{addr:04X}")}))
                })
                .build(),
        )?;
    }

    // 9. disassemble
    {
        let sim = Arc::clone(&sim);
        engine.register_tool(
            Tool::builder("disassemble", "Disassemble instructions from CH559 Code Flash")
                .param("address", ParamType::Integer { min: Some(0), max: Some(65535) }, "Start address (default current PC)", false)
                .param("count", ParamType::Integer { min: Some(1), max: Some(256) }, "Number of instructions (default 16)", false)
                .see("E003")
                .example(json!({"address": 0, "count": 8}))
                .handler(move |args| {
                    let s = lock_sim(&sim);
                    let mut addr = args.get("address").and_then(|v| v.as_u64()).map(|v| v as u16).unwrap_or(s.cpu.pc);
                    let count = args.get("count").and_then(|v| v.as_u64()).unwrap_or(16).min(256);
                    let mut lines = Vec::new();
                    for _ in 0..count {
                        let (mnem, len) = disassemble_one(addr, |a| s.memory.read_code(a));
                        let bytes: Vec<String> = (0..len)
                            .map(|i| format!("{:02X}", s.memory.read_code(addr.wrapping_add(i))))
                            .collect();
                        lines.push(json!({
                            "address": format!("0x{addr:04X}"),
                            "bytes": bytes.join(" "),
                            "mnemonic": mnem,
                        }));
                        addr = addr.wrapping_add(len);
                    }
                    json_ok(json!({"instructions": lines}))
                })
                .build(),
        )?;
    }

    // 10. breakpoint
    {
        let sim = Arc::clone(&sim);
        engine.register_tool(
            Tool::builder("breakpoint", "Manage PC breakpoints and IRAM/XRAM/SFR/GPIO watchpoints")
                .param("action", ParamType::Enum(vec!["add".into(), "remove".into(), "list".into(), "clear".into()]), "Breakpoint action", true)
                .param("kind", ParamType::Enum(vec!["pc".into(), "sfr".into(), "iram".into(), "xram".into(), "gpio".into()]), "Target kind (default pc)", false)
                .param("address", ParamType::Integer { min: Some(0), max: Some(65535) }, "Address for pc/sfr/iram/xram", false)
                .param("port", ParamType::Integer { min: Some(0), max: Some(5) }, "GPIO port (0..5)", false)
                .param("pin", ParamType::Integer { min: Some(0), max: Some(7) }, "GPIO pin (0..7)", false)
                .param("on_read", ParamType::Boolean, "Trigger watchpoint on read", false)
                .param("on_write", ParamType::Boolean, "Trigger watchpoint on write (default true)", false)
                .param("id", ParamType::Integer { min: Some(1), max: None }, "Watchpoint ID to remove", false)
                .see("mcp-tools")
                .example(json!({"action": "add", "kind": "pc", "address": 16}))
                .handler(move |args| {
                    let Some(action) = args.get("action").and_then(|v| v.as_str()) else {
                        return err_res("Missing 'action'");
                    };
                    let kind = args.get("kind").and_then(|v| v.as_str()).unwrap_or("pc");
                    let mut s = lock_sim(&sim);
                    match action {
                        "add" => match kind {
                            "pc" => {
                                let addr = match parse_u16_arg(&args, "address") {
                                    Ok(Some(a)) => a,
                                    Ok(None) => return err_res("Missing 'address'"),
                                    Err(e) => return err_res(e),
                                };
                                s.breakpoints.insert(addr);
                            }
                            "iram" | "xram" | "sfr" => {
                                let addr = match parse_u16_arg(&args, "address") {
                                    Ok(Some(a)) => a,
                                    Ok(None) => return err_res("Missing 'address'"),
                                    Err(e) => return err_res(e),
                                };
                                if kind == "sfr" && !(0x80..=0xFF).contains(&addr) {
                                    return err_res("SFR watchpoint address must be in 0x80..=0xFF");
                                }
                                let on_read = args.get("on_read").and_then(|v| v.as_bool()).unwrap_or(false);
                                let on_write = args.get("on_write").and_then(|v| v.as_bool()).unwrap_or(true);
                                let target = match kind {
                                    "iram" => WatchpointTarget::Iram { address: addr as u8, on_read, on_write },
                                    "sfr" => WatchpointTarget::Sfr { address: addr as u8, on_read, on_write },
                                    _ => WatchpointTarget::Xram { address: addr, on_read, on_write },
                                };
                                s.add_watchpoint(target);
                            }
                            "gpio" => {
                                let port = args.get("port").and_then(|v| v.as_u64()).unwrap_or(0) as u8;
                                let pin = args.get("pin").and_then(|v| v.as_u64()).unwrap_or(0) as u8;
                                s.add_watchpoint(WatchpointTarget::Gpio { port, pin });
                            }
                            _ => return err_res("Invalid breakpoint kind"),
                        },
                        "remove" => {
                            if kind == "pc" {
                                if let Ok(Some(addr)) = parse_u16_arg(&args, "address") {
                                    s.breakpoints.remove(&addr);
                                } else {
                                    return err_res("Missing 'address' for PC breakpoint removal");
                                }
                            } else if let Some(id) = args.get("id").and_then(|v| v.as_u64()) {
                                let before = s.watchpoints.len();
                                s.watchpoints.retain(|w| w.id != id as usize);
                                if s.watchpoints.len() == before {
                                    return err_res(format!("Watchpoint ID {id} not found"));
                                }
                            } else {
                                return err_res("Missing 'id' for watchpoint removal");
                            }
                        }
                        "clear" => {
                            s.breakpoints.clear();
                            s.watchpoints.clear();
                        }
                        "list" => {}
                        _ => return err_res("Invalid action"),
                    }
                    let bps: Vec<String> = s.breakpoints.iter().map(|a| format!("0x{a:04X}")).collect();
                    json_ok(json!({
                        "pc_breakpoints": bps,
                        "watchpoints": s.watchpoints,
                    }))
                })
                .build(),
        )?;
    }

    // 11. gpio_state
    {
        let sim = Arc::clone(&sim);
        engine.register_tool(
            Tool::builder("gpio_state", "Read GPIO port pin levels, output latches, direction, pull-ups, and external drives")
                .param("port", ParamType::Integer { min: Some(0), max: Some(5) }, "Optional port number 0..5", false)
                .see("ch559-architecture")
                .example(json!({"port": 1}))
                .handler(move |args| {
                    let s = lock_sim(&sim);
                    let g = &s.peripherals.gpio;
                    let filter_port = args.get("port").and_then(|v| v.as_u64()).map(|v| v as u8);
                    let mut ports = Vec::new();
                    for p in 0..6u8 {
                        if filter_port.is_some() && filter_port != Some(p) {
                            continue;
                        }
                        let pin_levels: Vec<_> = (0..8u8).map(|b| g.resolve_pin(p, b)).collect();
                        let ext_drives: Vec<_> = g.external[p as usize].to_vec();
                        let (dir, pu, latch) = match p {
                            0..=3 => {
                                let r = &g.ports[p as usize];
                                (r.dir, r.pu, r.latch)
                            }
                            4 => (g.p4_dir, g.p4_pu, g.p4_out),
                            _ => (0, 0, g.read_p5_in()),
                        };
                        ports.push(json!({
                            "port": p,
                            "pins_byte": format!("0x{:02X}", g.read_port_pins(p)),
                            "latch": format!("0x{latch:02X}"),
                            "dir": format!("0x{dir:02X}"),
                            "pu": format!("0x{pu:02X}"),
                            "levels": pin_levels,
                            "external": ext_drives,
                        }));
                    }
                    json_ok(json!({
                        "port_cfg": format!("0x{:02X}", g.port_cfg),
                        "pin_func": format!("0x{:02X}", g.pin_func),
                        "gpio_ie": format!("0x{:02X}", g.gpio_ie),
                        "ports": ports,
                    }))
                })
                .build(),
        )?;
    }

    // 12. gpio_set_pin
    {
        let sim = Arc::clone(&sim);
        engine.register_tool(
            Tool::builder("gpio_set_pin", "Drive an external GPIO pin to high, low, or floating")
                .param("port", ParamType::Integer { min: Some(0), max: Some(5) }, "Port 0..5", true)
                .param("pin", ParamType::Integer { min: Some(0), max: Some(7) }, "Pin 0..7", true)
                .param("state", ParamType::Enum(vec!["high".into(), "low".into(), "floating".into()]), "External drive state", true)
                .see("vcd-waveforms")
                .example(json!({"port": 3, "pin": 2, "state": "low"}))
                .handler(move |args| {
                    let Some(port) = args.get("port").and_then(|v| v.as_u64()).map(|v| v as u8) else {
                        return err_res("Missing 'port'");
                    };
                    let Some(pin) = args.get("pin").and_then(|v| v.as_u64()).map(|v| v as u8) else {
                        return err_res("Missing 'pin'");
                    };
                    let Some(state) = args.get("state").and_then(|v| v.as_str()) else {
                        return err_res("Missing 'state'");
                    };
                    let drive = match PinDrive::from_str_opt(state) {
                        Some(d) => d,
                        None => return err_res("Invalid pin state"),
                    };
                    let mut s = lock_sim(&sim);
                    s.peripherals.gpio.set_external(port, pin, drive);
                    s.sample_vcd();
                    let resolved = s.peripherals.gpio.resolve_pin(port, pin);
                    json_ok(json!({
                        "port": port,
                        "pin": pin,
                        "external": drive,
                        "resolved": resolved,
                    }))
                })
                .build(),
        )?;
    }

    // 13. uart_io
    {
        let sim = Arc::clone(&sim);
        engine.register_tool(
            Tool::builder("uart_io", "Read UART0/UART1 transmitted data or inject RX bytes")
                .param("uart", ParamType::Integer { min: Some(0), max: Some(1) }, "UART index (0 or 1)", true)
                .param("action", ParamType::Enum(vec!["read_tx".into(), "inject_rx".into(), "clear_tx".into()]), "UART I/O action", true)
                .param("text", ParamType::String, "UTF-8 text for inject_rx", false)
                .param("hex", ParamType::String, "Hex bytes for inject_rx", false)
                .see("mcp-tools")
                .example(json!({"uart": 0, "action": "read_tx"}))
                .handler(move |args| {
                    let Some(uart) = args.get("uart").and_then(|v| v.as_u64()).map(|v| v as u8) else {
                        return err_res("Missing 'uart'");
                    };
                    let Some(action) = args.get("action").and_then(|v| v.as_str()) else {
                        return err_res("Missing 'action'");
                    };
                    let mut s = lock_sim(&sim);
                    match action {
                        "read_tx" => {
                            let bytes = if uart == 0 {
                                s.peripherals.uart0.tx_log.clone()
                            } else {
                                s.peripherals.uart1.tx_log.clone()
                            };
                            let text = String::from_utf8_lossy(&bytes).to_string();
                            let hex = bytes.iter().map(|b| format!("{b:02X}")).collect::<Vec<_>>().join(" ");
                            json_ok(json!({"uart": uart, "len": bytes.len(), "text": text, "hex": hex}))
                        }
                        "clear_tx" => {
                            if uart == 0 {
                                s.peripherals.uart0.tx_log.clear();
                            } else {
                                s.peripherals.uart1.tx_log.clear();
                            }
                            json_ok(json!({"uart": uart, "cleared": true}))
                        }
                        "inject_rx" => {
                            let bytes = if let Some(h) = args.get("hex").and_then(|v| v.as_str()) {
                                match decode_hex_bytes(h) {
                                    Ok(b) => b,
                                    Err(e) => return err_res(e),
                                }
                            } else if let Some(t) = args.get("text").and_then(|v| v.as_str()) {
                                t.as_bytes().to_vec()
                            } else {
                                return err_res("Provide 'text' or 'hex' for inject_rx");
                            };
                            let len = bytes.len();
                            if uart == 0 {
                                s.peripherals.uart0.inject_rx(&bytes);
                            } else {
                                s.peripherals.uart1.inject_rx(&bytes);
                            }
                            json_ok(json!({"uart": uart, "injected_bytes": len}))
                        }
                        _ => err_res("Invalid UART action"),
                    }
                })
                .build(),
        )?;
    }

    // 14. spi_io
    {
        let sim = Arc::clone(&sim);
        engine.register_tool(
            Tool::builder("spi_io", "Inspect SPI0/SPI1 TX logs, queue MISO RX bytes, or toggle loopback")
                .param("spi", ParamType::Integer { min: Some(0), max: Some(1) }, "SPI controller (0 or 1)", true)
                .param("action", ParamType::Enum(vec!["read_tx".into(), "queue_rx".into(), "set_loopback".into(), "clear_tx".into()]), "SPI action", true)
                .param("hex", ParamType::String, "Hex bytes for queue_rx", false)
                .param("loopback", ParamType::Boolean, "Enable or disable MOSI->MISO loopback", false)
                .see("mcp-tools")
                .example(json!({"spi": 0, "action": "set_loopback", "loopback": true}))
                .handler(move |args| {
                    let Some(spi) = args.get("spi").and_then(|v| v.as_u64()).map(|v| v as u8) else {
                        return err_res("Missing 'spi'");
                    };
                    let Some(action) = args.get("action").and_then(|v| v.as_str()) else {
                        return err_res("Missing 'action'");
                    };
                    let mut s = lock_sim(&sim);
                    match action {
                        "read_tx" => {
                            let bytes = if spi == 0 {
                                s.peripherals.spi0.tx_log.clone()
                            } else {
                                s.peripherals.spi1.tx_log.clone()
                            };
                            let hex = bytes.iter().map(|b| format!("{b:02X}")).collect::<Vec<_>>().join(" ");
                            json_ok(json!({"spi": spi, "len": bytes.len(), "hex": hex, "bytes": bytes}))
                        }
                        "clear_tx" => {
                            if spi == 0 {
                                s.peripherals.spi0.tx_log.clear();
                            } else {
                                s.peripherals.spi1.tx_log.clear();
                            }
                            json_ok(json!({"spi": spi, "cleared": true}))
                        }
                        "queue_rx" => {
                            let hex = match args.get("hex").and_then(|v| v.as_str()) {
                                Some(h) => h,
                                None => return err_res("Missing 'hex' for queue_rx"),
                            };
                            let bytes = match decode_hex_bytes(hex) {
                                Ok(b) => b,
                                Err(e) => return err_res(e),
                            };
                            let len = bytes.len();
                            if spi == 0 {
                                s.peripherals.spi0.rx_queue.extend(bytes);
                            } else {
                                s.peripherals.spi1.rx_queue.extend(bytes);
                            }
                            json_ok(json!({"spi": spi, "queued": len}))
                        }
                        "set_loopback" => {
                            let lb = args.get("loopback").and_then(|v| v.as_bool()).unwrap_or(true);
                            if spi == 0 {
                                s.peripherals.spi0.loopback = lb;
                            } else {
                                s.peripherals.spi1.loopback = lb;
                            }
                            json_ok(json!({"spi": spi, "loopback": lb}))
                        }
                        _ => err_res("Invalid SPI action"),
                    }
                })
                .build(),
        )?;
    }

    // 15. adc_set
    {
        let sim = Arc::clone(&sim);
        engine.register_tool(
            Tool::builder("adc_set", "Set simulated ADC channel input value (raw 11-bit or millivolts)")
                .param("channel", ParamType::Integer { min: Some(0), max: Some(7) }, "ADC channel 0..7", true)
                .param("value", ParamType::Integer { min: Some(0), max: Some(2047) }, "Raw 11-bit value (0..2047)", false)
                .param("mv", ParamType::Integer { min: Some(0), max: Some(3300) }, "Voltage in millivolts (0..3300)", false)
                .see("mcp-tools")
                .example(json!({"channel": 0, "mv": 1650}))
                .handler(move |args| {
                    let Some(ch) = args.get("channel").and_then(|v| v.as_u64()).map(|v| v as u8) else {
                        return err_res("Missing 'channel'");
                    };
                    let mut s = lock_sim(&sim);
                    if let Some(v) = args.get("value").and_then(|v| v.as_u64()) {
                        s.peripherals.adc.set_channel_raw(ch, v as u16);
                    } else if let Some(mv) = args.get("mv").and_then(|v| v.as_u64()) {
                        s.peripherals.adc.set_channel_mv(ch, mv as u16);
                    } else {
                        return err_res("Specify 'value' or 'mv'");
                    }
                    json_ok(json!({
                        "channel": ch,
                        "raw_11bit": s.peripherals.adc.channels_raw[ch as usize],
                    }))
                })
                .build(),
        )?;
    }

    // 16. usb_control
    {
        let sim = Arc::clone(&sim);
        engine.register_tool(
            Tool::builder("usb_control", "Control and inspect CH559 USB Device and Host controller simulation")
                .param(
                    "action",
                    ParamType::Enum(vec![
                        "status".into(),
                        "read_log".into(),
                        "bus_reset".into(),
                        "suspend".into(),
                        "device_transfer".into(),
                        "host_attach".into(),
                        "host_queue_response".into(),
                    ]),
                    "USB control action",
                    true,
                )
                .param("token", ParamType::Enum(vec!["setup".into(), "in".into(), "out".into(), "sof".into()]), "USB token for device_transfer", false)
                .param("ep", ParamType::Integer { min: Some(0), max: Some(4) }, "Endpoint 0..4", false)
                .param("hex", ParamType::String, "Hex payload bytes", false)
                .param("port", ParamType::Integer { min: Some(0), max: Some(1) }, "Root hub port (0 or 1) for host_attach", false)
                .param("attached", ParamType::Boolean, "Attach state for host_attach", false)
                .param("low_speed", ParamType::Boolean, "Low-speed device flag for host_attach", false)
                .param("suspended", ParamType::Boolean, "Suspend state for suspend action", false)
                .param("handshake", ParamType::Enum(vec!["ack".into(), "nak".into(), "stall".into(), "timeout".into()]), "Handshake for host_queue_response", false)
                .see("usb-simulation")
                .example(json!({"action": "bus_reset"}))
                .handler(move |args| {
                    let Some(action) = args.get("action").and_then(|v| v.as_str()) else {
                        return err_res("Missing 'action'");
                    };
                    let mut s = lock_sim(&sim);
                    let s = &mut *s;
                    match action {
                        "status" => {
                            let u = &s.peripherals.usb;
                            json_ok(json!({
                                "host_mode": u.is_host_mode(),
                                "usb_ctrl": format!("0x{:02X}", u.ctrl),
                                "udev_ctrl": format!("0x{:02X}", u.udev_ctrl),
                                "usb_int_fg": format!("0x{:02X}", u.int_fg),
                                "usb_int_st": format!("0x{:02X}", u.int_st),
                                "usb_int_en": format!("0x{:02X}", u.int_en),
                                "usb_dev_ad": format!("0x{:02X}", u.dev_ad),
                                "usb_hub_st": format!("0x{:02X}", u.hub_st),
                                "uep0_dma": format!("0x{:04X}", u.ep_dma[0]),
                                "uep1_dma": format!("0x{:04X}", u.ep_dma[1]),
                                "uep2_dma": format!("0x{:04X}", u.ep_dma[2]),
                                "uep3_dma": format!("0x{:04X}", u.ep_dma[3]),
                                "log_count": u.event_log.len(),
                            }))
                        }
                        "read_log" => json_ok(json!({"events": s.peripherals.usb.event_log})),
                        "bus_reset" => {
                            s.peripherals.usb.trigger_bus_reset(s.cpu.cycles);
                            s.sample_vcd();
                            json_ok(json!({"bus_reset": true}))
                        }
                        "suspend" => {
                            let susp = args.get("suspended").and_then(|v| v.as_bool()).unwrap_or(true);
                            s.peripherals.usb.trigger_suspend(s.cpu.cycles, susp);
                            json_ok(json!({"suspended": susp}))
                        }
                        "device_transfer" => {
                            let tok_str = args.get("token").and_then(|v| v.as_str()).unwrap_or("setup");
                            let token = match UsbToken::from_str_opt(tok_str) {
                                Some(t) => t,
                                None => return err_res("Invalid USB token"),
                            };
                            let ep = args.get("ep").and_then(|v| v.as_u64()).unwrap_or(0) as u8;
                            let data = if let Some(h) = args.get("hex").and_then(|v| v.as_str()) {
                                match decode_hex_bytes(h) {
                                    Ok(b) => b,
                                    Err(e) => return err_res(e),
                                }
                            } else {
                                Vec::new()
                            };
                            let out = s.peripherals.usb.device_transfer(
                                s.cpu.cycles,
                                token,
                                ep,
                                &data,
                                &mut s.memory.xram,
                            );
                            s.sample_vcd();
                            json_ok(serde_json::to_value(out).unwrap_or_default())
                        }
                        "host_attach" => {
                            let port = args.get("port").and_then(|v| v.as_u64()).unwrap_or(0) as u8;
                            let attached = args.get("attached").and_then(|v| v.as_bool()).unwrap_or(true);
                            let ls = args.get("low_speed").and_then(|v| v.as_bool()).unwrap_or(false);
                            s.peripherals.usb.host_set_attach(
                                s.cpu.cycles,
                                port,
                                attached,
                                ls,
                                &mut s.peripherals.gpio,
                            );
                            s.sample_vcd();
                            json_ok(json!({"port": port, "attached": attached, "low_speed": ls}))
                        }
                        "host_queue_response" => {
                            let hs = args.get("handshake").and_then(|v| v.as_str()).unwrap_or("ack");
                            let pid = match hs {
                                "ack" => 0x02,
                                "nak" => 0x0A,
                                "stall" => 0x0E,
                                "timeout" => 0x00,
                                _ => 0x02,
                            };
                            let data = if let Some(h) = args.get("hex").and_then(|v| v.as_str()) {
                                match decode_hex_bytes(h) {
                                    Ok(b) => b,
                                    Err(e) => return err_res(e),
                                }
                            } else {
                                Vec::new()
                            };
                            s.peripherals.usb.queue_host_response(pid, data);
                            json_ok(json!({"queued": true, "queue_len": s.peripherals.usb.host_response_queue.len()}))
                        }
                        _ => err_res("Invalid USB action"),
                    }
                })
                .build(),
        )?;
    }

    // 17. vcd_control
    {
        let sim = Arc::clone(&sim);
        engine.register_tool(
            Tool::builder("vcd_control", "Start, stop, flush, or inspect IEEE 1364 VCD waveform recording and signal transitions")
                .param("action", ParamType::Enum(vec!["start".into(), "stop".into(), "flush".into(), "status".into(), "transitions".into()]), "VCD action", true)
                .param("path", ParamType::String, "Output .vcd file path for 'start'", false)
                .param("signals", ParamType::StringArray, "Signal groups to record (sys, gpio, timers, uart, spi, usb)", false)
                .param("limit", ParamType::Integer { min: Some(1), max: Some(1000) }, "Max transitions to return", false)
                .param("signal_filter", ParamType::String, "Substring filter on signal name", false)
                .see("vcd-waveforms")
                .example(json!({"action": "status"}))
                .handler(move |args| {
                    let Some(action) = args.get("action").and_then(|v| v.as_str()) else {
                        return err_res("Missing 'action'");
                    };
                    let mut s = lock_sim(&sim);
                    match action {
                        "start" => {
                            let path = args.get("path").and_then(|v| v.as_str()).map(PathBuf::from);
                            let groups: Option<Vec<String>> = args
                                .get("signals")
                                .and_then(|v| v.as_array())
                                .map(|arr| arr.iter().filter_map(|x| x.as_str().map(String::from)).collect());
                            if let Err(e) = s.start_vcd(path.clone(), groups.as_deref()) {
                                return err_res(format!("Failed to start VCD: {e}"));
                            }
                            json_ok(json!({
                                "active": s.vcd.is_active(),
                                "path": s.vcd.path(),
                                "groups": s.vcd.groups(),
                            }))
                        }
                        "stop" => {
                            if let Err(e) = s.vcd.stop() {
                                return err_res(format!("Failed to stop VCD: {e}"));
                            }
                            json_ok(json!({"active": false, "total_transitions": s.vcd.total_transitions}))
                        }
                        "flush" => {
                            if let Err(e) = s.vcd.flush() {
                                return err_res(format!("Failed to flush VCD: {e}"));
                            }
                            json_ok(json!({"flushed": true, "total_transitions": s.vcd.total_transitions}))
                        }
                        "status" => json_ok(json!({
                            "active": s.vcd.is_active(),
                            "path": s.vcd.path(),
                            "groups": s.vcd.groups(),
                            "buffered_transitions": s.vcd.transitions.len(),
                            "total_transitions": s.vcd.total_transitions,
                        })),
                        "transitions" => {
                            let limit = args.get("limit").and_then(|v| v.as_u64()).unwrap_or(100) as usize;
                            let filter = args.get("signal_filter").and_then(|v| v.as_str());
                            let items: Vec<_> = s
                                .vcd
                                .transitions
                                .iter()
                                .rev()
                                .filter(|t| filter.map(|f| t.signal.contains(f)).unwrap_or(true))
                                .take(limit)
                                .cloned()
                                .collect();
                            json_ok(json!({"transitions": items}))
                        }
                        _ => err_res("Invalid VCD action"),
                    }
                })
                .build(),
        )?;
    }

    // 18. stimulus_load
    {
        let sim = Arc::clone(&sim);
        engine.register_tool(
            Tool::builder("stimulus_load", "Load timestamped external stimulus events from JSON file or inline JSON")
                .param("path", ParamType::String, "Path to stimulus JSON file", false)
                .param("json", ParamType::String, "Inline stimulus JSON string", false)
                .param("clear_existing", ParamType::Boolean, "Clear previously queued stimuli (default true)", false)
                .see("stimulus")
                .example(json!({"json": "{\"events\":[{\"time_us\":10,\"type\":\"set_pin\",\"port\":3,\"pin\":2,\"state\":\"low\"}]}", "clear_existing": true}))
                .handler(move |args| {
                    let clear = args.get("clear_existing").and_then(|v| v.as_bool()).unwrap_or(true);
                    let mut s = lock_sim(&sim);
                    let res = if let Some(j) = args.get("json").and_then(|v| v.as_str()) {
                        s.load_stimulus_json(j, clear)
                    } else if let Some(p) = args.get("path").and_then(|v| v.as_str()) {
                        s.load_stimulus_file(p, clear)
                    } else {
                        return err_res("Provide 'path' or 'json'");
                    };
                    match res {
                        Ok(added) => json_ok(json!({
                            "added": added,
                            "pending_events": s.stimulus.pending_count(),
                        })),
                        Err(e) => err_res(e.to_string()),
                    }
                })
                .build(),
        )?;
    }

    // 19. trace_read
    {
        let sim = Arc::clone(&sim);
        engine.register_tool(
            Tool::builder("trace_read", "Read recent executed instructions from the trace ring buffer")
                .param("limit", ParamType::Integer { min: Some(1), max: Some(1024) }, "Number of recent trace entries (default 32)", false)
                .see("E003")
                .example(json!({"limit": 16}))
                .handler(move |args| {
                    let limit = args.get("limit").and_then(|v| v.as_u64()).unwrap_or(32) as usize;
                    let s = lock_sim(&sim);
                    let start = s.trace.len().saturating_sub(limit);
                    let entries: Vec<_> = s.trace.iter().skip(start).cloned().collect();
                    json_ok(json!({"entries": entries}))
                })
                .build(),
        )?;
    }

    Ok(engine)
}
