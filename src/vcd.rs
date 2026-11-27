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

#[derive(Debug, Clone)]
struct SignalDef {
    id: String,
    name: String,
    width: u8,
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

fn format_vec(val: u32, width: u8) -> String {
    let mut s = String::with_capacity(width as usize + 1);
    s.push('b');
    for i in (0..width).rev() {
        s.push(if ((val >> i) & 1) != 0 { '1' } else { '0' });
    }
    s
}

fn port_vec_value(pins: &[LogicLevel; 8]) -> String {
    let mut s = String::with_capacity(9);
    s.push('b');
    for i in (0..8).rev() {
        s.push(pins[i].to_vcd_char());
    }
    s
}

pub struct VcdTracer {
    active: bool,
    path: Option<PathBuf>,
    writer: Option<BufWriter<File>>,
    groups: HashSet<String>,
    signals: Vec<SignalDef>,
    last_values: Vec<Option<String>>,
    last_time_ns: Option<u64>,
    header_written: bool,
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
        let mut add = |group: &'static str, name: String, width: u8| {
            if self.groups.contains(group) {
                let id = make_vcd_id(self.signals.len());
                self.signals.push(SignalDef {
                    id,
                    name,
                    width,
                });
            }
        };

        add("sys", "sys.pc".to_string(), 16);
        add("sys", "sys.irq_active".to_string(), 1);
        add("sys", "sys.irq_num".to_string(), 4);
        add("sys", "sys.safe_mode".to_string(), 1);

        for port in 0..6u8 {
            add("gpio", format!("gpio.p{port}.port"), 8);
            for pin in 0..8u8 {
                add("gpio", format!("gpio.p{port}.p{port}_{pin}"), 1);
            }
        }

        for name in ["t0_ovf", "t1_ovf", "t2_ovf", "t3_ovf", "pwm1", "pwm2", "pwm3"] {
            add("timers", format!("timers.{name}"), 1);
        }
        for name in ["uart0_tx", "uart0_rx", "uart1_tx", "uart1_rx"] {
            add("uart", format!("uart.{name}"), 1);
        }
        for name in ["spi0_sck", "spi0_mosi", "spi0_miso", "spi1_sck", "spi1_mosi", "spi1_miso"] {
            add("spi", format!("spi.{name}"), 1);
        }
        for name in ["usb_bus_rst", "usb_transfer", "usb_h0_attach", "usb_h1_attach"] {
            add("usb", format!("usb.{name}"), 1);
        }

        self.last_values = vec![None; self.signals.len()];
        self.last_time_ns = None;
        self.header_written = false;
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
                        sig.id,
                        leaf,
                        sig.width,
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

    fn eval_signal(&self, name: &str, snap: &VcdSnapshot) -> String {
        match name {
            "sys.pc" => format_vec(snap.pc as u32, 16),
            "sys.irq_active" => if snap.irq_active { "1" } else { "0" }.to_string(),
            "sys.irq_num" => format_vec(snap.irq_num as u32, 4),
            "sys.safe_mode" => if snap.safe_mode { "1" } else { "0" }.to_string(),
            "timers.t0_ovf" => if snap.t0_ovf { "1" } else { "0" }.to_string(),
            "timers.t1_ovf" => if snap.t1_ovf { "1" } else { "0" }.to_string(),
            "timers.t2_ovf" => if snap.t2_ovf { "1" } else { "0" }.to_string(),
            "timers.t3_ovf" => if snap.t3_ovf { "1" } else { "0" }.to_string(),
            "timers.pwm1" => if snap.pwm1 { "1" } else { "0" }.to_string(),
            "timers.pwm2" => if snap.pwm2 { "1" } else { "0" }.to_string(),
            "timers.pwm3" => if snap.pwm3 { "1" } else { "0" }.to_string(),
            "uart.uart0_tx" => if snap.uart0_tx { "1" } else { "0" }.to_string(),
            "uart.uart0_rx" => if snap.uart0_rx { "1" } else { "0" }.to_string(),
            "uart.uart1_tx" => if snap.uart1_tx { "1" } else { "0" }.to_string(),
            "uart.uart1_rx" => if snap.uart1_rx { "1" } else { "0" }.to_string(),
            "spi.spi0_sck" => if snap.spi0_sck { "1" } else { "0" }.to_string(),
            "spi.spi0_mosi" => if snap.spi0_mosi { "1" } else { "0" }.to_string(),
            "spi.spi0_miso" => if snap.spi0_miso { "1" } else { "0" }.to_string(),
            "spi.spi1_sck" => if snap.spi1_sck { "1" } else { "0" }.to_string(),
            "spi.spi1_mosi" => if snap.spi1_mosi { "1" } else { "0" }.to_string(),
            "spi.spi1_miso" => if snap.spi1_miso { "1" } else { "0" }.to_string(),
            "usb.usb_bus_rst" => if snap.usb_bus_rst { "1" } else { "0" }.to_string(),
            "usb.usb_transfer" => if snap.usb_transfer { "1" } else { "0" }.to_string(),
            "usb.usb_h0_attach" => if snap.usb_h0_attach { "1" } else { "0" }.to_string(),
            "usb.usb_h1_attach" => if snap.usb_h1_attach { "1" } else { "0" }.to_string(),
            _ => {
                if let Some(rest) = name.strip_prefix("gpio.p") {
                    let port = rest.as_bytes().first().map(|b| b - b'0').unwrap_or(0) as usize;
                    if rest.ends_with(".port") {
                        return port_vec_value(&snap.pins[port]);
                    }
                    if let Some((_, pin_s)) = rest.rsplit_once('_') {
                        if let Ok(pin) = pin_s.parse::<usize>() {
                            return snap.pins[port][pin].to_vcd_char().to_string();
                        }
                    }
                }
                "0".to_string()
            }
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

        let mut changed: Vec<(usize, String)> = Vec::new();
        for idx in 0..self.signals.len() {
            let name = self.signals[idx].name.clone();
            let val = self.eval_signal(&name, snap);
            let same = self.last_values[idx].as_deref() == Some(val.as_str());
            if is_initial || !same {
                changed.push((idx, val));
            }
        }

        if changed.is_empty() {
            return Ok(());
        }

        if is_initial {
            if let Some(w) = self.writer.as_mut() {
                writeln!(w, "#{time_ns}")?;
                writeln!(w, "$dumpvars")?;
                for (idx, val) in &changed {
                    let sig = &self.signals[*idx];
                    if sig.width == 1 {
                        writeln!(w, "{val}{}", sig.id)?;
                    } else {
                        writeln!(w, "{val} {}", sig.id)?;
                    }
                }
                writeln!(w, "$end")?;
            }
            self.last_time_ns = Some(time_ns);
        } else {
            let emit_ts = self.last_time_ns != Some(time_ns);
            if let Some(w) = self.writer.as_mut() {
                if emit_ts {
                    writeln!(w, "#{time_ns}")?;
                }
                for (idx, val) in &changed {
                    let sig = &self.signals[*idx];
                    if sig.width == 1 {
                        writeln!(w, "{val}{}", sig.id)?;
                    } else {
                        writeln!(w, "{val} {}", sig.id)?;
                    }
                }
            }
            self.last_time_ns = Some(time_ns);
        }

        for (idx, val) in changed {
            let sig_name = self.signals[idx].name.clone();
            self.last_values[idx] = Some(val.clone());
            self.total_transitions += 1;
            if self.transitions.len() >= MAX_RING_TRANSITIONS {
                self.transitions.pop_front();
            }
            self.transitions.push_back(VcdTransition {
                time_ns,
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
