use crate::cpu::{Cpu, CpuBus, ResetKind};
use crate::disasm::disassemble_one;
use crate::loader::{decode_hex_bytes, load_firmware_file, parse_intel_hex, FirmwareFormat, FirmwareImage, LoaderError};
use crate::memory::Memory;
use crate::peripherals::gpio::{LogicLevel, PinDrive};
use crate::peripherals::usb::UsbToken;
use crate::peripherals::Peripherals;
use crate::stimulus::{StimulusAction, StimulusError, StimulusQueue};
use crate::vcd::{VcdSnapshot, VcdTracer};
use serde::Serialize;
use std::collections::{BTreeSet, VecDeque};
use std::path::{Path, PathBuf};

const MAX_TRACE_ENTRIES: usize = 1024;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum WatchpointTarget {
    Iram { address: u8, on_read: bool, on_write: bool },
    Xram { address: u16, on_read: bool, on_write: bool },
    Sfr { address: u8, on_read: bool, on_write: bool },
    Gpio { port: u8, pin: u8 },
}

#[derive(Debug, Clone, Serialize)]
pub struct Watchpoint {
    pub id: usize,
    pub target: WatchpointTarget,
}

#[derive(Debug, Clone, Serialize)]
pub struct TraceEntry {
    pub seq: u64,
    pub cycle: u64,
    pub time_ns: u64,
    pub pc: u16,
    pub opcode: u8,
    pub disasm: String,
    pub acc: u8,
    pub b: u8,
    pub psw: u8,
    pub sp: u8,
    pub dptr: u16,
    pub irq_taken: Option<u8>,
    pub odd_penalty: u8,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum StopReason {
    Completed,
    Breakpoint { pc: u16 },
    Watchpoint { id: usize, detail: String },
    HaltLoop { pc: u16 },
    InvalidOpcode { pc: u16, opcode: u8 },
}

#[derive(Debug, Clone, Default)]
pub struct RunConfig {
    pub max_cycles: Option<u64>,
    pub max_instructions: Option<u64>,
    pub duration_us: Option<f64>,
    pub stop_on_halt: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct RunOutcome {
    pub stop_reason: StopReason,
    pub instructions_executed: u64,
    pub cycles_executed: u64,
    pub total_cycles: u64,
    pub total_instructions: u64,
    pub time_ns: u64,
    pub pc: u16,
}

#[derive(Debug, Clone, Serialize)]
pub struct CpuStateSnapshot {
    pub pc: u16,
    pub sp: u8,
    pub acc: u8,
    pub b: u8,
    pub psw: u8,
    pub dptr0: u16,
    pub dptr1: u16,
    pub active_dptr: usize,
    pub r: [u8; 8],
    pub cycles: u64,
    pub instructions: u64,
    pub time_ns: u64,
    pub fsys_hz: u32,
    pub safe_mode: bool,
    pub ie: u8,
    pub ie_ex: u8,
    pub ip: u8,
    pub ip_ex: u8,
    pub active_irq_nesting: usize,
    pub next_disasm: String,
    pub firmware_loaded: bool,
    pub vcd_active: bool,
    pub pending_stimulus_events: usize,
}

struct SimBus<'a> {
    memory: &'a mut Memory,
    peripherals: &'a mut Peripherals,
    global_cfg: u8,
    wdog_if_cleared: bool,
    watchpoints: &'a [Watchpoint],
    watchpoint_hit: &'a mut Option<(usize, String)>,
}

impl<'a> CpuBus for SimBus<'a> {
    fn read_code(&self, addr: u16) -> u8 {
        self.memory.read_code(addr)
    }

    fn read_iram(&self, addr: u8) -> u8 {
        self.memory.read_iram(addr)
    }

    fn write_iram(&mut self, addr: u8, val: u8) {
        self.memory.write_iram(addr, val);
    }

    fn read_xdata(&mut self, addr: u16) -> u8 {
        self.peripherals.read_xdata(addr, self.memory)
    }

    fn write_xdata(&mut self, addr: u16, val: u8) {
        self.peripherals.write_xdata(addr, val, self.memory);
    }

    fn read_sfr(&mut self, addr: u8, rmw: bool) -> u8 {
        self.peripherals.read_sfr(addr, rmw, self.memory)
    }

    fn write_sfr(&mut self, addr: u8, val: u8) {
        let mut dummy_clk = 0u8;
        self.peripherals
            .write_sfr(addr, val, self.global_cfg, &mut dummy_clk, self.memory);
        if addr == crate::sfr::WDOG_COUNT {
            self.wdog_if_cleared = true;
        }
    }

    fn write_sfr_bit(&mut self, byte_addr: u8, bit: u8, val: bool) {
        let mut dummy_clk = 0u8;
        self.peripherals.write_sfr_bit(
            byte_addr,
            bit,
            val,
            self.global_cfg,
            &mut dummy_clk,
            self.memory,
        );
        if byte_addr == crate::sfr::WDOG_COUNT {
            self.wdog_if_cleared = true;
        }
    }

    fn poll_interrupts(&self, cpu: &Cpu) -> Option<(u8, bool)> {
        self.peripherals.poll_interrupts(cpu)
    }

    fn ack_interrupt(&mut self, int_no: u8) {
        self.peripherals.ack_interrupt(int_no);
    }

    fn on_watchpoint_iram(&mut self, addr: u8, is_write: bool) {
        for wp in self.watchpoints {
            if let WatchpointTarget::Iram {
                address,
                on_read,
                on_write,
            } = wp.target
            {
                if address == addr && ((is_write && on_write) || (!is_write && on_read)) {
                    *self.watchpoint_hit = Some((
                        wp.id,
                        format!(
                            "IRAM[0x{addr:02X}] {}",
                            if is_write { "write" } else { "read" }
                        ),
                    ));
                }
            }
        }
    }

    fn on_watchpoint_xdata(&mut self, addr: u16, is_write: bool) {
        for wp in self.watchpoints {
            if let WatchpointTarget::Xram {
                address,
                on_read,
                on_write,
            } = wp.target
            {
                if address == addr && ((is_write && on_write) || (!is_write && on_read)) {
                    *self.watchpoint_hit = Some((
                        wp.id,
                        format!(
                            "XRAM[0x{addr:04X}] {}",
                            if is_write { "write" } else { "read" }
                        ),
                    ));
                }
            }
        }
    }

    fn on_watchpoint_sfr(&mut self, addr: u8, is_write: bool) {
        for wp in self.watchpoints {
            if let WatchpointTarget::Sfr {
                address,
                on_read,
                on_write,
            } = wp.target
            {
                if address == addr && ((is_write && on_write) || (!is_write && on_read)) {
                    *self.watchpoint_hit = Some((
                        wp.id,
                        format!(
                            "SFR[0x{addr:02X}] {}",
                            if is_write { "write" } else { "read" }
                        ),
                    ));
                }
            }
        }
    }

    fn port2_latch(&self) -> u8 {
        self.peripherals.gpio.ports[2].latch
    }

    fn uart0_status_bits(&self) -> u8 {
        let mut v = 0u8;
        if self.peripherals.uart0.is_tx_busy() {
            v |= crate::sfr::B_UART0_TX;
        }
        if self.peripherals.uart0.is_rx_busy() {
            v |= crate::sfr::B_UART0_RX;
        }
        v
    }
}

pub struct Simulator {
    pub cpu: Cpu,
    pub memory: Memory,
    pub peripherals: Peripherals,
    pub vcd: VcdTracer,
    pub stimulus: StimulusQueue,
    pub time_ps: u128,
    time_ps_rem: u128,
    pub firmware_loaded: bool,
    pub breakpoints: BTreeSet<u16>,
    pub watchpoints: Vec<Watchpoint>,
    next_wp_id: usize,
    pub trace: VecDeque<TraceEntry>,
    prev_gpio_snapshot: [[LogicLevel; 8]; 6],
    last_irq_taken: Option<u8>,
}

impl Default for Simulator {
    fn default() -> Self {
        Self::new()
    }
}

impl Simulator {
    pub fn new() -> Self {
        let peripherals = Peripherals::new();
        let prev_gpio = peripherals.gpio.snapshot_pins();
        Self {
            cpu: Cpu::new(),
            memory: Memory::new(),
            peripherals,
            vcd: VcdTracer::new(),
            stimulus: StimulusQueue::new(),
            time_ps: 0,
            time_ps_rem: 0,
            firmware_loaded: false,
            breakpoints: BTreeSet::new(),
            watchpoints: Vec::new(),
            next_wp_id: 1,
            trace: VecDeque::new(),
            prev_gpio_snapshot: prev_gpio,
            last_irq_taken: None,
        }
    }

    pub fn time_ns(&self) -> u64 {
        (self.time_ps / 1000) as u64
    }

    pub fn load_firmware_file(
        &mut self,
        path: impl AsRef<Path>,
        format: FirmwareFormat,
        base_addr: u16,
        do_reset: bool,
    ) -> Result<FirmwareImage, LoaderError> {
        let img = load_firmware_file(path, format, base_addr)?;
        self.memory.clear_code();
        self.memory.load_firmware(&img);
        self.firmware_loaded = true;
        if do_reset {
            self.reset(ResetKind::PowerOn);
        }
        Ok(img)
    }

    pub fn load_intel_hex(&mut self, hex_text: &str, do_reset: bool) -> Result<FirmwareImage, LoaderError> {
        let img = parse_intel_hex(hex_text)?;
        self.memory.clear_code();
        self.memory.load_firmware(&img);
        self.firmware_loaded = true;
        if do_reset {
            self.reset(ResetKind::PowerOn);
        }
        Ok(img)
    }

    pub fn load_binary(&mut self, bytes: &[u8], base_addr: u16, do_reset: bool) -> FirmwareImage {
        let img = FirmwareImage::from_segments(vec![(base_addr, bytes.to_vec())]);
        self.memory.clear_code();
        self.memory.load_firmware(&img);
        self.firmware_loaded = true;
        if do_reset {
            self.reset(ResetKind::PowerOn);
        }
        img
    }

    pub fn reset(&mut self, kind: ResetKind) {
        self.cpu.reset(kind);
        self.peripherals.reset();
        if kind == ResetKind::PowerOn {
            self.memory.reset_ram();
            self.time_ps = 0;
            self.time_ps_rem = 0;
            self.trace.clear();
        }
        self.last_irq_taken = None;
        self.prev_gpio_snapshot = self.peripherals.gpio.snapshot_pins();
        self.sample_vcd();
    }

    pub fn start_vcd(&mut self, path: Option<PathBuf>, groups: Option<&[String]>) -> std::io::Result<()> {
        self.vcd.start(path, groups)?;
        self.sample_vcd();
        Ok(())
    }

    pub fn vcd_snapshot(&self) -> VcdSnapshot {
        let pins = self.peripherals.gpio.snapshot_pins();
        VcdSnapshot {
            pc: self.cpu.pc,
            irq_active: !self.cpu.active_irq_levels.is_empty(),
            irq_num: self.last_irq_taken.unwrap_or(0),
            safe_mode: self.cpu.safe_mode_active(),
            pins,
            t0_ovf: self.peripherals.last_tick.t0_overflows > 0,
            t1_ovf: self.peripherals.last_tick.t1_overflows > 0,
            t2_ovf: self.peripherals.last_tick.t2_overflows > 0,
            t3_ovf: self.peripherals.last_tick.t3_overflows > 0,
            pwm1: self.peripherals.timers.pwm1_out_state,
            pwm2: self.peripherals.timers.pwm2_out_state,
            pwm3: self.peripherals.timers.t3_pwm_state,
            uart0_tx: self.peripherals.uart0.tx_pin_state,
            uart0_rx: self.peripherals.uart0.rx_pin_state,
            uart1_tx: self.peripherals.uart1.tx_pin_state,
            uart1_rx: self.peripherals.uart1.rx_pin_state,
            spi0_sck: self.peripherals.spi0.sck_state,
            spi0_mosi: self.peripherals.spi0.mosi_state,
            spi0_miso: self.peripherals.spi0.miso_state,
            spi1_sck: self.peripherals.spi1.sck_state,
            spi1_mosi: self.peripherals.spi1.mosi_state,
            spi1_miso: self.peripherals.spi1.miso_state,
            usb_bus_rst: (self.peripherals.usb.mis_st & 0x08) != 0,
            usb_transfer: (self.peripherals.usb.int_fg & 0x02) != 0,
            usb_h0_attach: (self.peripherals.usb.hub_st & 0x08) != 0,
            usb_h1_attach: (self.peripherals.usb.hub_st & 0x80) != 0,
        }
    }

    pub fn sample_vcd(&mut self) {
        if self.vcd.is_active() {
            let snap = self.vcd_snapshot();
            let t = self.time_ns();
            if let Err(e) = self.vcd.sample(t, &snap) {
                self.vcd.last_error = Some(e.to_string());
            }
        }
    }

    pub fn load_stimulus_file(&mut self, path: impl AsRef<Path>, clear: bool) -> Result<usize, StimulusError> {
        self.stimulus.load_file(path, clear)
    }

    pub fn load_stimulus_json(&mut self, json: &str, clear: bool) -> Result<usize, StimulusError> {
        self.stimulus.load_json(json, clear)
    }

    fn apply_due_stimuli(&mut self) {
        let actions = self.stimulus.pop_due(self.time_ps, self.cpu.cycles);
        for action in actions {
            match action {
                StimulusAction::SetPin { port, pin, state } => {
                    if let Some(drive) = PinDrive::from_str_opt(&state) {
                        self.peripherals.gpio.set_external(port, pin, drive);
                    }
                }
                StimulusAction::UartRx { uart, data, hex } => {
                    let bytes = if let Some(h) = hex {
                        decode_hex_bytes(&h).unwrap_or_default()
                    } else if let Some(d) = data {
                        d.into_bytes()
                    } else {
                        Vec::new()
                    };
                    if uart == 0 {
                        self.peripherals.uart0.inject_rx(&bytes);
                    } else {
                        self.peripherals.uart1.inject_rx(&bytes);
                    }
                }
                StimulusAction::SpiRx { spi, bytes } => {
                    if spi == 0 {
                        self.peripherals.spi0.rx_queue.extend(bytes);
                    } else {
                        self.peripherals.spi1.rx_queue.extend(bytes);
                    }
                }
                StimulusAction::SetAdc { channel, value, mv } => {
                    if let Some(v) = value {
                        self.peripherals.adc.set_channel_raw(channel, v);
                    } else if let Some(m) = mv {
                        self.peripherals.adc.set_channel_mv(channel, m);
                    }
                }
                StimulusAction::UsbBusReset => {
                    self.peripherals.usb.trigger_bus_reset(self.cpu.cycles);
                }
                StimulusAction::UsbSuspend { suspended } => {
                    self.peripherals.usb.trigger_suspend(self.cpu.cycles, suspended);
                }
                StimulusAction::UsbDeviceTransfer { token, ep, hex } => {
                    if let Some(tok) = UsbToken::from_str_opt(&token) {
                        let data = hex
                            .as_deref()
                            .and_then(|h| decode_hex_bytes(h).ok())
                            .unwrap_or_default();
                        self.peripherals.usb.device_transfer(
                            self.cpu.cycles,
                            tok,
                            ep,
                            &data,
                            &mut self.memory.xram,
                        );
                    }
                }
                StimulusAction::UsbHostAttach {
                    port,
                    attached,
                    low_speed,
                } => {
                    self.peripherals.usb.host_set_attach(
                        self.cpu.cycles,
                        port,
                        attached,
                        low_speed.unwrap_or(false),
                        &mut self.peripherals.gpio,
                    );
                }
                StimulusAction::UsbHostResponse { handshake, hex } => {
                    let pid = match handshake.to_ascii_lowercase().as_str() {
                        "ack" => 0x02,
                        "nak" => 0x0A,
                        "stall" => 0x0E,
                        "timeout" => 0x00,
                        _ => 0x02,
                    };
                    let data = hex
                        .as_deref()
                        .and_then(|h| decode_hex_bytes(h).ok())
                        .unwrap_or_default();
                    self.peripherals.usb.queue_host_response(pid, data);
                }
            }
        }
    }

    pub fn add_watchpoint(&mut self, target: WatchpointTarget) -> usize {
        if matches!(target, WatchpointTarget::Gpio { .. }) {
            self.prev_gpio_snapshot = self.peripherals.gpio.snapshot_pins();
        }
        let id = self.next_wp_id;
        self.next_wp_id += 1;
        self.watchpoints.push(Watchpoint { id, target });
        id
    }

    pub fn step_one(&mut self, stop_on_halt: bool) -> (u32, Option<StopReason>) {
        self.apply_due_stimuli();

        let cycle_start = self.cpu.cycles;
        let pre_gpio_regs = self.peripherals.gpio.cpu_regs_snapshot();
        let mut wp_hit = None;

        let step_res = {
            let mut bus = SimBus {
                memory: &mut self.memory,
                peripherals: &mut self.peripherals,
                global_cfg: self.cpu.global_cfg,
                wdog_if_cleared: false,
                watchpoints: &self.watchpoints,
                watchpoint_hit: &mut wp_hit,
            };
            let res = self.cpu.step(&mut bus);
            if bus.wdog_if_cleared {
                self.cpu.clock_cfg &= !crate::sfr::B_WDOG_IF_TO;
            }
            res
        };
        let (disasm_str, _) = disassemble_one(step_res.pc_before, |a| self.memory.read_code(a));

        if let Some(irq) = step_res.irq_taken {
            self.last_irq_taken = Some(irq);
        }

        let fsys_hz = self.cpu.fsys_hz() as u128;
        let post_gpio_regs = self.peripherals.gpio.cpu_regs_snapshot();
        let gpio_changed = post_gpio_regs != pre_gpio_regs;
        let n = step_res.cycles.max(1);

        // Advance peripherals, stimuli, and VCD at 1T granularity, committing CPU GPIO writes
        // on the final writeback cycle of the instruction.
        self.cpu.cycles = cycle_start;
        if gpio_changed && n > 1 {
            self.peripherals.gpio.restore_cpu_regs(pre_gpio_regs);
        }

        let has_gpio_wp = self
            .watchpoints
            .iter()
            .any(|w| matches!(w.target, WatchpointTarget::Gpio { .. }));
        let vcd_active = self.vcd.is_active();

        for sub in 1..=n {
            if sub == n && gpio_changed && n > 1 {
                self.peripherals.gpio.restore_cpu_regs(post_gpio_regs);
            }

            self.cpu.cycles = self.cpu.cycles.wrapping_add(1);
            let num = 1_000_000_000_000u128 + self.time_ps_rem;
            self.time_ps += num / fsys_hz;
            self.time_ps_rem = num % fsys_hz;

            self.apply_due_stimuli();
            self.peripherals
                .tick(1, &mut self.cpu, &mut self.memory);

            if has_gpio_wp && wp_hit.is_none() {
                let new_gpio = self.peripherals.gpio.snapshot_pins();
                for wp in &self.watchpoints {
                    if let WatchpointTarget::Gpio { port, pin } = wp.target {
                        let p = port as usize;
                        let b = pin as usize;
                        if p < 6 && b < 8 && new_gpio[p][b] != self.prev_gpio_snapshot[p][b] {
                            wp_hit = Some((
                                wp.id,
                                format!("GPIO P{p}.{b} -> {:?}", new_gpio[p][b]),
                            ));
                            break;
                        }
                    }
                }
                self.prev_gpio_snapshot = new_gpio;
            }

            if vcd_active {
                self.sample_vcd();
            }
        }

        if self.trace.len() >= MAX_TRACE_ENTRIES {
            self.trace.pop_front();
        }
        self.trace.push_back(TraceEntry {
            seq: self.cpu.instructions,
            cycle: self.cpu.cycles,
            time_ns: self.time_ns(),
            pc: step_res.pc_before,
            opcode: step_res.opcode,
            disasm: disasm_str,
            acc: self.cpu.acc,
            b: self.cpu.b,
            psw: self.cpu.psw,
            sp: self.cpu.sp,
            dptr: self.cpu.active_dptr(),
            irq_taken: step_res.irq_taken,
            odd_penalty: step_res.odd_penalty,
        });

        if self.cpu.sw_reset_pending {
            self.reset(ResetKind::Software);
        } else if self.cpu.wdog_reset_pending {
            self.reset(ResetKind::Watchdog);
        }

        let stop = if let Some((id, detail)) = wp_hit {
            Some(StopReason::Watchpoint { id, detail })
        } else if step_res.invalid_opcode {
            Some(StopReason::InvalidOpcode {
                pc: step_res.pc_before,
                opcode: step_res.opcode,
            })
        } else if stop_on_halt && step_res.halted_loop {
            Some(StopReason::HaltLoop {
                pc: step_res.pc_before,
            })
        } else {
            None
        };

        (step_res.cycles, stop)
    }

    pub fn run(&mut self, cfg: RunConfig) -> RunOutcome {
        let start_cycles = self.cpu.cycles;
        let start_instr = self.cpu.instructions;
        let target_time_ps = cfg
            .duration_us
            .map(|us| self.time_ps + (us.max(0.0) * 1_000_000.0).round() as u128);

        let mut stop_reason = StopReason::Completed;

        loop {
            if let Some(mc) = cfg.max_cycles {
                if self.cpu.cycles - start_cycles >= mc {
                    break;
                }
            }
            if let Some(mi) = cfg.max_instructions {
                if self.cpu.instructions - start_instr >= mi {
                    break;
                }
            }
            if let Some(tt) = target_time_ps {
                if self.time_ps >= tt {
                    break;
                }
            }

            // Check PC breakpoint before executing (skip on very first step if resuming from bp)
            let executed_so_far = self.cpu.instructions - start_instr;
            if executed_so_far > 0 && self.breakpoints.contains(&self.cpu.pc) {
                stop_reason = StopReason::Breakpoint { pc: self.cpu.pc };
                break;
            }

            let (_, maybe_stop) = self.step_one(cfg.stop_on_halt);
            if let Some(sr) = maybe_stop {
                stop_reason = sr;
                break;
            }

            // Also check if next PC hits breakpoint immediately if max limits didn't expire
            if self.breakpoints.contains(&self.cpu.pc) {
                stop_reason = StopReason::Breakpoint { pc: self.cpu.pc };
                break;
            }
        }

        let _ = self.vcd.flush();

        RunOutcome {
            stop_reason,
            instructions_executed: self.cpu.instructions - start_instr,
            cycles_executed: self.cpu.cycles - start_cycles,
            total_cycles: self.cpu.cycles,
            total_instructions: self.cpu.instructions,
            time_ns: self.time_ns(),
            pc: self.cpu.pc,
        }
    }

    pub fn state_snapshot(&self) -> CpuStateSnapshot {
        let mut r = [0u8; 8];
        for (i, slot) in r.iter_mut().enumerate() {
            *slot = self.memory.read_iram(self.cpu.r_addr(i as u8));
        }
        let (next_disasm, _) = disassemble_one(self.cpu.pc, |a| self.memory.read_code(a));
        CpuStateSnapshot {
            pc: self.cpu.pc,
            sp: self.cpu.sp,
            acc: self.cpu.acc,
            b: self.cpu.b,
            psw: self.cpu.psw,
            dptr0: self.cpu.dptr[0],
            dptr1: self.cpu.dptr[1],
            active_dptr: self.cpu.active_dptr_idx(),
            r,
            cycles: self.cpu.cycles,
            instructions: self.cpu.instructions,
            time_ns: self.time_ns(),
            fsys_hz: self.cpu.fsys_hz(),
            safe_mode: self.cpu.safe_mode_active(),
            ie: self.cpu.ie,
            ie_ex: self.cpu.ie_ex,
            ip: self.cpu.current_ip_with_flags(),
            ip_ex: self.cpu.current_ip_ex_with_flags(),
            active_irq_nesting: self.cpu.active_irq_levels.len(),
            next_disasm,
            firmware_loaded: self.firmware_loaded,
            vcd_active: self.vcd.is_active(),
            pending_stimulus_events: self.stimulus.pending_count(),
        }
    }
}
