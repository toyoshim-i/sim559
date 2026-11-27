use crate::peripherals::gpio::LogicLevel;
use serde::Serialize;
use std::collections::{HashSet, VecDeque};
use std::fs::File;
use std::io::{self, BufWriter, Write};
use std::path::{Path, PathBuf};

const MAX_RING_TRANSITIONS: usize = 10_000;

#[derive(Debug, Clone, Serialize)]
pub struct VcdTransition {
    pub time_ns: u64,
    pub signal: String,
    pub value: String,
}

#[derive(Debug, Clone)]
pub struct VcdSnapshot {
    pub pc: u16,
    pub irq_active: bool,
    pub irq_num: u8,
    pub safe_mode: bool,
    pub pins: [[LogicLevel; 8]; 6],
    pub t0_ovf: bool,
    pub t1_ovf: bool,
    pub t2_ovf: bool,
    pub t3_ovf: bool,
    pub pwm1: bool,
    pub pwm2: bool,
    pub pwm3: bool,
    pub uart0_tx: bool,
    pub uart0_rx: bool,
    pub uart1_tx: bool,
    pub uart1_rx: bool,
    pub spi0_sck: bool,
    pub spi0_mosi: bool,
    pub spi0_miso: bool,
    pub spi1_sck: bool,
    pub spi1_mosi: bool,
    pub spi1_miso: bool,
    pub usb_bus_rst: bool,
    pub usb_transfer: bool,
    pub usb_h0_attach: bool,
    pub usb_h1_attach: bool,
}

#[derive(Debug, Clone, Copy)]
enum SignalKind {
    SysPc,
    SysIrqActive,
    SysIrqNum,
    SysSafeMode,
    GpioPort(u8),
    GpioPin(u8, u8),
    TimerOvf(u8),
    Pwm(u8),
    UartPin(u8, bool),
    SpiPin(u8, u8),
    UsbFlag(u8),
}

#[derive(Debug, Clone)]
struct SignalDef {
    id: String,
    name: String,
    width: u8,
    kind: SignalKind,
}

fn make_vcd_id(index: usize) -> String {
    // Printable ASCII '!' (33) ..= '~' (126), base 94
    let mut n = index;
    let mut chars = Vec::new();
    loop {
        chars.push((b'!' + (n % 94) as u8) as char);
        n /= 94;
        if n == 0 {
            break;
        }
        n -= 1;
    }
    chars.into_iter().rev().collect()
}

fn encode_pin(level: LogicLevel) -> u32 {
    match level {
        LogicLevel::Low => 0,
        LogicLevel::High => 1,
        LogicLevel::HighZ => 2,
    }
}

fn decode_pin_char(code: u32) -> char {
    match code {
        0 => '0',
        1 => '1',
        _ => 'z',
    }
}

fn encode_port(pins: &[LogicLevel; 8]) -> u32 {
    let mut packed = 0u32;
    for (i, &lvl) in pins.iter().enumerate() {
        packed |= encode_pin(lvl) << (i * 2);
    }
    packed
}

fn format_vec(val: u32, width: u8) -> String {
    let mut s = String::with_capacity(width as usize + 1);
    s.push('b');
    for i in (0..width).rev() {
        s.push(if ((val >> i) & 1) != 0 { '1' } else { '0' });
    }
    s
}

fn format_port_vec(packed: u32) -> String {
    let mut s = String::with_capacity(9);
    s.push('b');
    for i in (0..8).rev() {
        s.push(decode_pin_char((packed >> (i * 2)) & 0x03));
    }
    s
}

pub struct VcdTracer {
    active: bool,
    path: Option<PathBuf>,
    writer: Option<BufWriter<File>>,
    groups: HashSet<String>,
    signals: Vec<SignalDef>,
    last_values: Vec<Option<u32>>,
    last_time_ns: Option<u64>,
    header_written: bool,
    pub last_error: Option<String>,
    pub transitions: VecDeque<VcdTransition>,
    pub total_transitions: u64,
}

impl Default for VcdTracer {
    fn default() -> Self {
        Self::new()
    }
}

impl VcdTracer {
    pub fn new() -> Self {
        Self {
            active: false,
            path: None,
            writer: None,
            groups: Self::all_groups(),
            signals: Vec::new(),
            last_values: Vec::new(),
            last_time_ns: None,
            header_written: false,
            last_error: None,
            transitions: VecDeque::new(),
            total_transitions: 0,
        }
    }

    pub fn all_groups() -> HashSet<String> {
        ["sys", "gpio", "timers", "uart", "spi", "usb"]
            .into_iter()
            .map(String::from)
            .collect()
    }

    pub fn is_active(&self) -> bool {
        self.active
    }

    pub fn path(&self) -> Option<&Path> {
        self.path.as_deref()
    }

    pub fn last_time_ns(&self) -> Option<u64> {
        self.last_time_ns
    }

    pub fn groups(&self) -> Vec<String> {
        let mut g: Vec<String> = self.groups.iter().cloned().collect();
        g.sort();
        g
    }

    pub fn start(&mut self, path: Option<PathBuf>, signal_groups: Option<&[String]>) -> io::Result<()> {
        self.stop()?;
        self.groups = match signal_groups {
            Some(list) if !list.is_empty() => list.iter().map(|s| s.to_ascii_lowercase()).collect(),
            _ => Self::all_groups(),
        };

        self.signals.clear();
        let mut add = |group: &'static str, name: String, width: u8, kind: SignalKind| {
            if self.groups.contains(group) {
                let id = make_vcd_id(self.signals.len());
                self.signals.push(SignalDef {
                    id,
                    name,
                    width,
                    kind,
                });
            }
        };

        add("sys", "sys.pc".to_string(), 16, SignalKind::SysPc);
        add("sys", "sys.irq_active".to_string(), 1, SignalKind::SysIrqActive);
        add("sys", "sys.irq_num".to_string(), 4, SignalKind::SysIrqNum);
        add("sys", "sys.safe_mode".to_string(), 1, SignalKind::SysSafeMode);

        for port in 0..6u8 {
            add("gpio", format!("gpio.p{port}.port"), 8, SignalKind::GpioPort(port));
            for pin in 0..8u8 {
                add("gpio", format!("gpio.p{port}.p{port}_{pin}"), 1, SignalKind::GpioPin(port, pin));
            }
        }

        for (idx, name) in ["t0_ovf", "t1_ovf", "t2_ovf", "t3_ovf"].into_iter().enumerate() {
            add("timers", format!("timers.{name}"), 1, SignalKind::TimerOvf(idx as u8));
        }
        for (idx, name) in ["pwm1", "pwm2", "pwm3"].into_iter().enumerate() {
            add("timers", format!("timers.{name}"), 1, SignalKind::Pwm(idx as u8));
        }
        add("uart", "uart.uart0_tx".to_string(), 1, SignalKind::UartPin(0, true));
        add("uart", "uart.uart0_rx".to_string(), 1, SignalKind::UartPin(0, false));
        add("uart", "uart.uart1_tx".to_string(), 1, SignalKind::UartPin(1, true));
        add("uart", "uart.uart1_rx".to_string(), 1, SignalKind::UartPin(1, false));

        for (idx, name) in ["spi0_sck", "spi0_mosi", "spi0_miso"].into_iter().enumerate() {
            add("spi", format!("spi.{name}"), 1, SignalKind::SpiPin(0, idx as u8));
        }
        for (idx, name) in ["spi1_sck", "spi1_mosi", "spi1_miso"].into_iter().enumerate() {
            add("spi", format!("spi.{name}"), 1, SignalKind::SpiPin(1, idx as u8));
        }

        for (idx, name) in ["usb_bus_rst", "usb_transfer", "usb_h0_attach", "usb_h1_attach"]
            .into_iter()
            .enumerate()
        {
            add("usb", format!("usb.{name}"), 1, SignalKind::UsbFlag(idx as u8));
        }

        self.last_values = vec![None; self.signals.len()];
        self.last_time_ns = None;
        self.header_written = false;
        self.last_error = None;
        self.transitions.clear();
        self.total_transitions = 0;

        if let Some(p) = path {
            if let Some(parent) = p.parent() {
                if !parent.as_os_str().is_empty() {
                    std::fs::create_dir_all(parent)?;
                }
            }
            let file = File::create(&p)?;
            self.writer = Some(BufWriter::new(file));
            self.path = Some(p);
        } else {
            self.writer = None;
            self.path = None;
        }
        self.active = true;
        Ok(())
    }

    fn write_header(&mut self) -> io::Result<()> {
        if self.header_written {
            return Ok(());
        }
        if let Some(w) = self.writer.as_mut() {
            writeln!(w, "$version sim559 {} $end", env!("CARGO_PKG_VERSION"))?;
            writeln!(w, "$timescale 1ns $end")?;
            writeln!(w, "$scope module ch559 $end")?;

            let mut current_scope: Vec<String> = Vec::new();
            for sig in &self.signals {
                let parts: Vec<&str> = sig.name.split('.').collect();
                let leaf = parts.last().copied().unwrap_or(&sig.name);
                let scope_path: Vec<String> = parts[..parts.len().saturating_sub(1)]
                    .iter()
                    .map(|s| (*s).to_string())
                    .collect();

                while current_scope.len() > scope_path.len()
                    || (!current_scope.is_empty() && current_scope != scope_path[..current_scope.len()])
                {
                    writeln!(w, "$upscope $end")?;
                    current_scope.pop();
                }
                for next in &scope_path[current_scope.len()..] {
                    writeln!(w, "$scope module {next} $end")?;
                    current_scope.push(next.clone());
                }

                if sig.width == 1 {
                    writeln!(w, "$var wire 1 {} {} $end", sig.id, leaf)?;
                } else {
                    writeln!(
                        w,
                        "$var wire {} {} {}[{}:0] $end",
                        sig.width,
                        sig.id,
                        leaf,
                        sig.width - 1
                    )?;
                }
            }
            while !current_scope.is_empty() {
                writeln!(w, "$upscope $end")?;
                current_scope.pop();
            }
            writeln!(w, "$upscope $end")?;
            writeln!(w, "$enddefinitions $end")?;
        }
        self.header_written = true;
        Ok(())
    }

    #[inline]
    fn eval_raw(kind: SignalKind, snap: &VcdSnapshot) -> u32 {
        match kind {
            SignalKind::SysPc => snap.pc as u32,
            SignalKind::SysIrqActive => u32::from(snap.irq_active),
            SignalKind::SysIrqNum => (snap.irq_num & 0x0F) as u32,
            SignalKind::SysSafeMode => u32::from(snap.safe_mode),
            SignalKind::GpioPort(p) => encode_port(&snap.pins[p as usize]),
            SignalKind::GpioPin(p, b) => encode_pin(snap.pins[p as usize][b as usize]),
            SignalKind::TimerOvf(0) => u32::from(snap.t0_ovf),
            SignalKind::TimerOvf(1) => u32::from(snap.t1_ovf),
            SignalKind::TimerOvf(2) => u32::from(snap.t2_ovf),
            SignalKind::TimerOvf(_) => u32::from(snap.t3_ovf),
            SignalKind::Pwm(0) => u32::from(snap.pwm1),
            SignalKind::Pwm(1) => u32::from(snap.pwm2),
            SignalKind::Pwm(_) => u32::from(snap.pwm3),
            SignalKind::UartPin(0, true) => u32::from(snap.uart0_tx),
            SignalKind::UartPin(0, false) => u32::from(snap.uart0_rx),
            SignalKind::UartPin(_, true) => u32::from(snap.uart1_tx),
            SignalKind::UartPin(_, false) => u32::from(snap.uart1_rx),
            SignalKind::SpiPin(0, 0) => u32::from(snap.spi0_sck),
            SignalKind::SpiPin(0, 1) => u32::from(snap.spi0_mosi),
            SignalKind::SpiPin(0, _) => u32::from(snap.spi0_miso),
            SignalKind::SpiPin(_, 0) => u32::from(snap.spi1_sck),
            SignalKind::SpiPin(_, 1) => u32::from(snap.spi1_mosi),
            SignalKind::SpiPin(_, _) => u32::from(snap.spi1_miso),
            SignalKind::UsbFlag(0) => u32::from(snap.usb_bus_rst),
            SignalKind::UsbFlag(1) => u32::from(snap.usb_transfer),
            SignalKind::UsbFlag(2) => u32::from(snap.usb_h0_attach),
            SignalKind::UsbFlag(_) => u32::from(snap.usb_h1_attach),
        }
    }

    fn format_raw(sig: &SignalDef, raw: u32) -> String {
        match sig.kind {
            SignalKind::GpioPort(_) => format_port_vec(raw),
            SignalKind::GpioPin(_, _) => decode_pin_char(raw).to_string(),
            _ if sig.width == 1 => {
                if raw != 0 {
                    "1".to_string()
                } else {
                    "0".to_string()
                }
            }
            _ => format_vec(raw, sig.width),
        }
    }

    pub fn sample(&mut self, time_ns: u64, snap: &VcdSnapshot) -> io::Result<()> {
        if !self.active {
            return Ok(());
        }
        let is_initial = !self.header_written;
        if is_initial {
            self.write_header()?;
        }

        let emit_time_ns = self.last_time_ns.map_or(time_ns, |prev| time_ns.max(prev));

        let mut changed: Vec<(usize, u32)> = Vec::new();
        for (idx, sig) in self.signals.iter().enumerate() {
            let raw = Self::eval_raw(sig.kind, snap);
            if is_initial || self.last_values[idx] != Some(raw) {
                changed.push((idx, raw));
            }
        }

        if changed.is_empty() {
            return Ok(());
        }

        let mut formatted: Vec<(usize, u32, String)> = Vec::with_capacity(changed.len());
        for (idx, raw) in changed {
            let val_str = Self::format_raw(&self.signals[idx], raw);
            formatted.push((idx, raw, val_str));
        }

        if is_initial {
            if let Some(w) = self.writer.as_mut() {
                writeln!(w, "#{emit_time_ns}")?;
                writeln!(w, "$dumpvars")?;
                for (idx, _, val) in &formatted {
                    let sig = &self.signals[*idx];
                    if sig.width == 1 {
                        writeln!(w, "{val}{}", sig.id)?;
                    } else {
                        writeln!(w, "{val} {}", sig.id)?;
                    }
                }
                writeln!(w, "$end")?;
            }
            self.last_time_ns = Some(emit_time_ns);
        } else {
            let emit_ts = self.last_time_ns != Some(emit_time_ns);
            if let Some(w) = self.writer.as_mut() {
                if emit_ts {
                    writeln!(w, "#{emit_time_ns}")?;
                }
                for (idx, _, val) in &formatted {
                    let sig = &self.signals[*idx];
                    if sig.width == 1 {
                        writeln!(w, "{val}{}", sig.id)?;
                    } else {
                        writeln!(w, "{val} {}", sig.id)?;
                    }
                }
            }
            self.last_time_ns = Some(emit_time_ns);
        }

        for (idx, raw, val) in formatted {
            let sig_name = self.signals[idx].name.clone();
            self.last_values[idx] = Some(raw);
            self.total_transitions += 1;
            if self.transitions.len() >= MAX_RING_TRANSITIONS {
                self.transitions.pop_front();
            }
            self.transitions.push_back(VcdTransition {
                time_ns: emit_time_ns,
                signal: sig_name,
                value: val,
            });
        }

        Ok(())
    }

    pub fn flush(&mut self) -> io::Result<()> {
        if let Some(w) = self.writer.as_mut() {
            w.flush()?;
        }
        Ok(())
    }

    pub fn stop(&mut self) -> io::Result<()> {
        if let Some(mut w) = self.writer.take() {
            w.flush()?;
        }
        self.active = false;
        Ok(())
    }
}

impl Drop for VcdTracer {
    fn drop(&mut self) {
        let _ = self.stop();
    }
}
