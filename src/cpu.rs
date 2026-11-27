use crate::sfr::*;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ResetKind {
    PowerOn,
    Software,
    Watchdog,
    Pin,
}

impl ResetKind {
    pub fn from_str_opt(s: Option<&str>) -> Option<Self> {
        match s.map(|v| v.to_ascii_lowercase()).as_deref() {
            None | Some("power_on") | Some("por") => Some(Self::PowerOn),
            Some("software") | Some("sw") => Some(Self::Software),
            Some("watchdog") | Some("wdog") | Some("wdt") => Some(Self::Watchdog),
            Some("pin") | Some("external") => Some(Self::Pin),
            _ => None,
        }
    }
}

/// Bus interface connecting the E8051 CPU core to memory and peripherals.
pub trait CpuBus {
    fn read_code(&self, addr: u16) -> u8;
    fn read_iram(&self, addr: u8) -> u8;
    fn write_iram(&mut self, addr: u8, val: u8);
    fn read_xdata(&mut self, addr: u16) -> u8;
    fn write_xdata(&mut self, addr: u16, val: u8);
    fn read_sfr(&mut self, addr: u8, rmw: bool) -> u8;
    fn write_sfr(&mut self, addr: u8, val: u8);
    fn write_sfr_bit(&mut self, byte_addr: u8, bit: u8, val: bool);
    fn poll_interrupts(&self, cpu: &Cpu) -> Option<(u8, bool)>;
    fn ack_interrupt(&mut self, int_no: u8);
    fn on_watchpoint_iram(&mut self, addr: u8, is_write: bool);
    fn on_watchpoint_xdata(&mut self, addr: u16, is_write: bool);
    fn on_watchpoint_sfr(&mut self, addr: u8, is_write: bool);
    fn port2_latch(&self) -> u8;
    fn uart0_status_bits(&self) -> u8;
}

#[derive(Debug, Clone, Copy)]
pub struct StepResult {
    pub pc_before: u16,
    pub opcode: u8,
    pub cycles: u32,
    pub irq_taken: Option<u8>,
    pub invalid_opcode: bool,
    pub halted_loop: bool,
}

#[derive(Debug, Clone)]
pub struct Cpu {
    pub pc: u16,
    pub sp: u8,
    pub acc: u8,
    pub b: u8,
    pub psw: u8,
    pub dptr: [u16; 2],
    pub xbus_aux: u8,

    // CH559 system / clock / power SFRs
    pub global_cfg: u8,
    pub pll_cfg: u8,
    pub clock_cfg: u8,
    pub pcon: u8,
    pub sleep_ctrl: u8,
    pub wake_ctrl: u8,
    pub reset_keep: u8,
    pub xbus_speed: u8,
    pub fxt_hz: u32,

    // Safe mode state
    safe_mod_stage: u8,
    pub safe_mod_cycles: u16,

    // Interrupt state
    pub ie: u8,
    pub ip: u8,
    pub ie_ex: u8,
    pub ip_ex: u8,
    pub active_irq_levels: Vec<bool>,
    pub irq_inhibit_one: bool,

    // Diagnostics / counters
    pub cycles: u64,
    pub instructions: u64,
    pub wdog_reset_pending: bool,
    pub sw_reset_pending: bool,
}

impl Default for Cpu {
    fn default() -> Self {
        Self::new()
    }
}

impl Cpu {
    pub fn new() -> Self {
        let mut cpu = Self {
            pc: 0,
            sp: 0x07,
            acc: 0,
            b: 0,
            psw: 0,
            dptr: [0, 0],
            xbus_aux: 0,
            global_cfg: B_BOOT_LOAD,
            pll_cfg: 0xD8,   // default: USB4x div=6, PLL mult=24 => 288MHz
            clock_cfg: 0x98, // default: internal osc en, div=24 => 12MHz
            pcon: RST_FLAG_POR,
            sleep_ctrl: 0,
            wake_ctrl: 0,
            reset_keep: 0,
            xbus_speed: 0xFF,
            fxt_hz: 12_000_000,
            safe_mod_stage: 0,
            safe_mod_cycles: 0,
            ie: 0,
            ip: 0,
            ie_ex: 0,
            ip_ex: 0,
            active_irq_levels: Vec::new(),
            irq_inhibit_one: false,
            cycles: 0,
            instructions: 0,
            wdog_reset_pending: false,
            sw_reset_pending: false,
        };
        cpu.update_parity();
        cpu
    }

    pub fn reset(&mut self, kind: ResetKind) {
        self.pc = 0;
        self.sp = 0x07;
        self.acc = 0;
        self.b = 0;
        self.psw = 0;
        self.dptr = [0, 0];
        self.xbus_aux = 0;
        self.pll_cfg = 0xD8;
        self.clock_cfg = 0x98;
        self.sleep_ctrl = 0;
        self.wake_ctrl = 0;
        self.xbus_speed = 0xFF;
        self.safe_mod_stage = 0;
        self.safe_mod_cycles = 0;
        self.ie = 0;
        self.ip = 0;
        self.ie_ex = 0;
        self.ip_ex = 0;
        self.active_irq_levels.clear();
        self.irq_inhibit_one = false;
        self.wdog_reset_pending = false;
        self.sw_reset_pending = false;

        match kind {
            ResetKind::PowerOn => {
                self.global_cfg = B_BOOT_LOAD;
                self.pcon = RST_FLAG_POR;
                self.reset_keep = 0;
                self.cycles = 0;
                self.instructions = 0;
            }
            ResetKind::Software => {
                self.global_cfg &= !(B_BOOT_LOAD | B_SW_RESET | B_CODE_WE | B_DATA_WE);
                self.pcon = (self.pcon & !MASK_RST_FLAG & !B_PD) | RST_FLAG_SW;
            }
            ResetKind::Watchdog => {
                self.global_cfg &= !(B_SW_RESET | B_CODE_WE | B_DATA_WE);
                self.pcon = (self.pcon & !MASK_RST_FLAG & !B_PD) | RST_FLAG_WDOG;
            }
            ResetKind::Pin => {
                self.global_cfg &= !(B_SW_RESET | B_CODE_WE | B_DATA_WE);
                self.pcon = (self.pcon & !MASK_RST_FLAG & !B_PD) | RST_FLAG_PIN;
            }
        }
        self.update_parity();
    }

    #[inline]
    pub fn safe_mode_active(&self) -> bool {
        self.safe_mod_cycles > 0
    }

    pub fn fsys_hz(&self) -> u32 {
        let fosc: u64 = if (self.clock_cfg & B_OSC_EN_INT) != 0 {
            12_000_000
        } else {
            self.fxt_hz as u64
        };
        let mult = (self.pll_cfg & MASK_PLL_MULT) as u64;
        let fpll = if mult == 0 { fosc } else { fosc * mult };
        let div = (self.clock_cfg & MASK_SYS_CK_DIV) as u64;
        let div = if div == 0 { 32 } else { div };
        (fpll / div).max(1) as u32
    }

    #[inline]
    pub fn active_dptr_idx(&self) -> usize {
        (self.xbus_aux & B_DPS) as usize
    }

    #[inline]
    pub fn active_dptr(&self) -> u16 {
        self.dptr[self.active_dptr_idx()]
    }

    #[inline]
    pub fn set_active_dptr(&mut self, val: u16) {
        let idx = self.active_dptr_idx();
        self.dptr[idx] = val;
    }

    #[inline]
    pub fn bank_base(&self) -> u8 {
        self.psw & 0x18
    }

    #[inline]
    pub fn r_addr(&self, reg: u8) -> u8 {
        self.bank_base() | (reg & 0x07)
    }

    #[inline]
    pub fn update_parity(&mut self) {
        if self.acc.count_ones() & 1 == 1 {
            self.psw |= 0x01;
        } else {
            self.psw &= !0x01;
        }
    }

    #[inline]
    fn cy(&self) -> bool {
        (self.psw & 0x80) != 0
    }

    #[inline]
    fn set_cy(&mut self, v: bool) {
        if v {
            self.psw |= 0x80;
        } else {
            self.psw &= !0x80;
        }
    }

    #[inline]
    fn set_ac(&mut self, v: bool) {
        if v {
            self.psw |= 0x40;
        } else {
            self.psw &= !0x40;
        }
    }

    #[inline]
    fn set_ov(&mut self, v: bool) {
        if v {
            self.psw |= 0x04;
        } else {
            self.psw &= !0x04;
        }
    }

    pub fn current_ip_with_flags(&self) -> u8 {
        let mut val = self.ip & 0x3F;
        if let Some(&high) = self.active_irq_levels.last() {
            if high {
                val |= B_PH_FLAG;
            } else {
                val |= B_PL_FLAG;
            }
        }
        val
    }

    pub fn current_ip_ex_with_flags(&self) -> u8 {
        let mut val = self.ip_ex & 0x7F;
        if self.active_irq_levels.len() == 1 {
            val |= B_IP_LEVEL;
        }
        val
    }

    pub fn read_cpu_sfr(&self, addr: u8) -> Option<u8> {
        Some(match addr {
            SP => self.sp,
            DPL => (self.active_dptr() & 0xFF) as u8,
            DPH => (self.active_dptr() >> 8) as u8,
            PCON => self.pcon,
            SAFE_MOD => CH559_CHIP_ID,
            XBUS_AUX => {
                let mut v = self.xbus_aux & !B_SAFE_MOD_ACT;
                if self.safe_mode_active() {
                    v |= B_SAFE_MOD_ACT;
                }
                v
            }
            IE => self.ie,
            GLOBAL_CFG => self.global_cfg,
            PLL_CFG => self.pll_cfg,
            CLOCK_CFG => self.clock_cfg,
            IP => self.current_ip_with_flags(),
            PSW => self.psw,
            ACC => self.acc,
            IE_EX => self.ie_ex,
            IP_EX => self.current_ip_ex_with_flags(),
            SLEEP_CTRL => self.sleep_ctrl,
            WAKE_CTRL => self.wake_ctrl,
            B => self.b,
            XBUS_SPEED => self.xbus_speed,
            RESET_KEEP => self.reset_keep,
            _ => return None,
        })
    }

    pub fn write_cpu_sfr(&mut self, addr: u8, val: u8) -> bool {
        match addr {
            SP => self.sp = val,
            DPL => {
                let hi = self.active_dptr() & 0xFF00;
                self.set_active_dptr(hi | (val as u16));
            }
            DPH => {
                let lo = self.active_dptr() & 0x00FF;
                self.set_active_dptr(lo | ((val as u16) << 8));
            }
            PCON => {
                // Keep read-only reset flags [5:4]
                self.pcon = (self.pcon & MASK_RST_FLAG) | (val & !MASK_RST_FLAG);
            }
            SAFE_MOD => match val {
                0x55 => {
                    self.safe_mod_stage = 1;
                }
                0xAA if self.safe_mod_stage == 1 => {
                    self.safe_mod_stage = 0;
                    self.safe_mod_cycles = 64;
                }
                0x00 => {
                    self.safe_mod_stage = 0;
                    self.safe_mod_cycles = 0;
                }
                _ => {
                    self.safe_mod_stage = 0;
                }
            },
            XBUS_AUX => {
                // Read-only: B_UART0_TX, B_UART0_RX, B_SAFE_MOD_ACT
                self.xbus_aux = val & 0x1F;
            }
            IE => {
                self.ie = val;
                self.irq_inhibit_one = true;
            }
            GLOBAL_CFG => {
                if self.safe_mode_active() {
                    // B_BOOT_LOAD is read-only
                    self.global_cfg = (self.global_cfg & B_BOOT_LOAD) | (val & !B_BOOT_LOAD);
                    if (val & B_SW_RESET) != 0 {
                        self.sw_reset_pending = true;
                    }
                }
            }
            PLL_CFG => {
                if self.safe_mode_active() {
                    self.pll_cfg = val;
                }
            }
            CLOCK_CFG => {
                if self.safe_mode_active() {
                    // B_WDOG_IF_TO is read-only
                    self.clock_cfg = (self.clock_cfg & B_WDOG_IF_TO) | (val & !B_WDOG_IF_TO);
                }
            }
            IP => {
                self.ip = val & 0x3F;
                self.irq_inhibit_one = true;
            }
            PSW => {
                self.psw = val;
                self.update_parity();
            }
            ACC => {
                self.acc = val;
                self.update_parity();
            }
            IE_EX => {
                self.ie_ex = val;
                self.irq_inhibit_one = true;
            }
            IP_EX => {
                self.ip_ex = val & 0x7F;
                self.irq_inhibit_one = true;
            }
            SLEEP_CTRL => {
                if self.safe_mode_active() {
                    self.sleep_ctrl = val;
                }
            }
            WAKE_CTRL => {
                if self.safe_mode_active() {
                    self.wake_ctrl = val;
                }
            }
            B => self.b = val,
            XBUS_SPEED => self.xbus_speed = val,
            RESET_KEEP => self.reset_keep = val,
            _ => return false,
        }
        true
    }

    fn read_direct<BUS: CpuBus>(&mut self, bus: &mut BUS, addr: u8, rmw: bool) -> u8 {
        if addr < 0x80 {
            bus.on_watchpoint_iram(addr, false);
            bus.read_iram(addr)
        } else {
            bus.on_watchpoint_sfr(addr, false);
            if let Some(v) = self.read_cpu_sfr(addr) {
                if addr == XBUS_AUX {
                    v | bus.uart0_status_bits()
                } else {
                    v
                }
            } else {
                bus.read_sfr(addr, rmw)
            }
        }
    }

    fn write_direct<BUS: CpuBus>(&mut self, bus: &mut BUS, addr: u8, val: u8) {
        if addr < 0x80 {
            bus.write_iram(addr, val);
            bus.on_watchpoint_iram(addr, true);
        } else {
            if !self.write_cpu_sfr(addr, val) {
                bus.write_sfr(addr, val);
            }
            bus.on_watchpoint_sfr(addr, true);
        }
    }

    fn read_bit<BUS: CpuBus>(&mut self, bus: &mut BUS, bit_addr: u8, rmw: bool) -> bool {
        let byte_addr = if bit_addr < 0x80 {
            0x20 + (bit_addr >> 3)
        } else {
            bit_addr & 0xF8
        };
        let bit = bit_addr & 0x07;
        let v = self.read_direct(bus, byte_addr, rmw);
        ((v >> bit) & 1) != 0
    }

    fn write_bit<BUS: CpuBus>(&mut self, bus: &mut BUS, bit_addr: u8, val: bool) {
        if bit_addr < 0x80 {
            let byte_addr = 0x20 + (bit_addr >> 3);
            let bit = bit_addr & 0x07;
            let cur = self.read_direct(bus, byte_addr, true);
            let next = if val {
                cur | (1 << bit)
            } else {
                cur & !(1 << bit)
            };
            self.write_direct(bus, byte_addr, next);
        } else {
            let byte_addr = bit_addr & 0xF8;
            let bit = bit_addr & 0x07;
            if self.read_cpu_sfr(byte_addr).is_some() {
                let cur = self.read_direct(bus, byte_addr, true);
                let next = if val {
                    cur | (1 << bit)
                } else {
                    cur & !(1 << bit)
                };
                self.write_direct(bus, byte_addr, next);
            } else {
                bus.write_sfr_bit(byte_addr, bit, val);
                bus.on_watchpoint_sfr(byte_addr, true);
            }
        }
    }

    fn read_indirect<BUS: CpuBus>(&self, bus: &mut BUS, addr: u8) -> u8 {
        bus.on_watchpoint_iram(addr, false);
        bus.read_iram(addr)
    }

    fn write_indirect<BUS: CpuBus>(&self, bus: &mut BUS, addr: u8, val: u8) {
        bus.write_iram(addr, val);
        bus.on_watchpoint_iram(addr, true);
    }

    fn push<BUS: CpuBus>(&mut self, bus: &mut BUS, val: u8) {
        self.sp = self.sp.wrapping_add(1);
        self.write_indirect(bus, self.sp, val);
    }

    fn pop<BUS: CpuBus>(&mut self, bus: &mut BUS) -> u8 {
        let v = self.read_indirect(bus, self.sp);
        self.sp = self.sp.wrapping_sub(1);
        v
    }

    fn fetch8<BUS: CpuBus>(&mut self, bus: &BUS) -> u8 {
        let v = bus.read_code(self.pc);
        self.pc = self.pc.wrapping_add(1);
        v
    }

    fn fetch16_be<BUS: CpuBus>(&mut self, bus: &BUS) -> u16 {
        let hi = self.fetch8(bus) as u16;
        let lo = self.fetch8(bus) as u16;
        (hi << 8) | lo
    }

    fn rel_jump(&mut self, rel: u8) {
        let offset = rel as i8 as i16;
        self.pc = self.pc.wrapping_add(offset as u16);
    }

    fn add_acc(&mut self, rhs: u8, carry_in: bool) {
        let a = self.acc as u16;
        let b = rhs as u16;
        let c = if carry_in { 1u16 } else { 0u16 };
        let sum = a + b + c;
        let ac = ((self.acc & 0x0F) + (rhs & 0x0F) + (c as u8)) > 0x0F;
        let ov = (((self.acc ^ rhs) & 0x80) == 0) && (((self.acc ^ (sum as u8)) & 0x80) != 0);
        self.acc = sum as u8;
        self.set_cy(sum > 0xFF);
        self.set_ac(ac);
        self.set_ov(ov);
        self.update_parity();
    }

    fn subb_acc(&mut self, rhs: u8) {
        let a = self.acc as i16;
        let b = rhs as i16;
        let c = if self.cy() { 1i16 } else { 0i16 };
        let diff = a - b - c;
        let ac = ((self.acc & 0x0F) as i16 - (rhs & 0x0F) as i16 - c) < 0;
        let res = diff as u8;
        let ov = (((self.acc ^ rhs) & 0x80) != 0) && (((self.acc ^ res) & 0x80) != 0);
        self.acc = res;
        self.set_cy(diff < 0);
        self.set_ac(ac);
        self.set_ov(ov);
        self.update_parity();
    }

    fn pdata_addr<BUS: CpuBus>(&self, bus: &BUS, ri: u8) -> u16 {
        if (self.global_cfg & B_XIR_XSFR) != 0 {
            0x2400 | (ri as u16)
        } else {
            ((bus.port2_latch() as u16) << 8) | (ri as u16)
        }
    }

    pub fn can_take_interrupt(&self, high_prio: bool) -> bool {
        if (self.ie & B_EA) == 0 || (self.ie & B_E_DIS) != 0 {
            return false;
        }
        match self.active_irq_levels.last() {
            None => true,
            Some(false) => high_prio, // high priority preempts low priority
            Some(true) => false,      // already in high priority ISR
        }
    }

    pub fn step<BUS: CpuBus>(&mut self, bus: &mut BUS) -> StepResult {
        // Check interrupts before fetching next instruction (unless inhibited for 1 instruction)
        let inhibit = std::mem::take(&mut self.irq_inhibit_one);
        let mut irq_taken = None;
        let mut irq_cycles: u32 = 0;
        if !inhibit {
            if let Some((int_no, high_prio)) = bus.poll_interrupts(self) {
                if self.can_take_interrupt(high_prio) {
                    bus.ack_interrupt(int_no);
                    if int_no == INT_NO_WDOG {
                        self.clock_cfg &= !B_WDOG_IF_TO;
                    }
                    let ret = self.pc;
                    self.push(bus, (ret & 0xFF) as u8);
                    self.push(bus, (ret >> 8) as u8);
                    self.active_irq_levels.push(high_prio);
                    self.pc = interrupt_vector(int_no);
                    irq_taken = Some(int_no);
                    irq_cycles = 4;
                }
            }
        }

        let pc_before = self.pc;
        let opcode = self.fetch8(bus);
        let mut invalid_opcode = false;

        let cycles: u32 = match opcode {
            0x00 => 1, // NOP
            0x01 | 0x21 | 0x41 | 0x61 | 0x81 | 0xA1 | 0xC1 | 0xE1 => {
                // AJMP addr11
                let lo = self.fetch8(bus) as u16;
                let page = self.pc & 0xF800;
                let hi = ((opcode as u16) >> 5) << 8;
                self.pc = page | hi | lo;
                3
            }
            0x02 => {
                // LJMP addr16
                self.pc = self.fetch16_be(bus);
                4
            }
            0x03 => {
                // RR A
                self.acc = self.acc.rotate_right(1);
                self.update_parity();
                1
            }
            0x04 => {
                // INC A
                self.acc = self.acc.wrapping_add(1);
                self.update_parity();
                1
            }
            0x05 => {
                // INC direct
                let addr = self.fetch8(bus);
                let v = self.read_direct(bus, addr, true).wrapping_add(1);
                self.write_direct(bus, addr, v);
                2
            }
            0x06 | 0x07 => {
                // INC @Ri
                let r_addr = self.r_addr(opcode & 1);
                let ptr = self.read_indirect(bus, r_addr);
                let v = self.read_indirect(bus, ptr).wrapping_add(1);
                self.write_indirect(bus, ptr, v);
                2
            }
            0x08..=0x0F => {
                // INC Rn
                let r_addr = self.r_addr(opcode & 7);
                let v = self.read_indirect(bus, r_addr).wrapping_add(1);
                self.write_indirect(bus, r_addr, v);
                1
            }
            0x10 => {
                // JBC bit, rel
                let bit = self.fetch8(bus);
                let rel = self.fetch8(bus);
                if self.read_bit(bus, bit, true) {
                    self.write_bit(bus, bit, false);
                    self.rel_jump(rel);
                }
                4
            }
            0x11 | 0x31 | 0x51 | 0x71 | 0x91 | 0xB1 | 0xD1 | 0xF1 => {
                // ACALL addr11
                let lo = self.fetch8(bus) as u16;
                let ret = self.pc;
                self.push(bus, (ret & 0xFF) as u8);
                self.push(bus, (ret >> 8) as u8);
                let page = self.pc & 0xF800;
                let hi = ((opcode as u16) >> 5) << 8;
                self.pc = page | hi | lo;
                4
            }
            0x12 => {
                // LCALL addr16
                let target = self.fetch16_be(bus);
                let ret = self.pc;
                self.push(bus, (ret & 0xFF) as u8);
                self.push(bus, (ret >> 8) as u8);
                self.pc = target;
                4
            }
            0x13 => {
                // RRC A
                let old_cy = if self.cy() { 0x80 } else { 0 };
                let new_cy = (self.acc & 0x01) != 0;
                self.acc = (self.acc >> 1) | old_cy;
                self.set_cy(new_cy);
                self.update_parity();
                1
            }
            0x14 => {
                // DEC A
                self.acc = self.acc.wrapping_sub(1);
                self.update_parity();
                1
            }
            0x15 => {
                // DEC direct
                let addr = self.fetch8(bus);
                let v = self.read_direct(bus, addr, true).wrapping_sub(1);
                self.write_direct(bus, addr, v);
                2
            }
            0x16 | 0x17 => {
                // DEC @Ri
                let r_addr = self.r_addr(opcode & 1);
                let ptr = self.read_indirect(bus, r_addr);
                let v = self.read_indirect(bus, ptr).wrapping_sub(1);
                self.write_indirect(bus, ptr, v);
                2
            }
            0x18..=0x1F => {
                // DEC Rn
                let r_addr = self.r_addr(opcode & 7);
                let v = self.read_indirect(bus, r_addr).wrapping_sub(1);
                self.write_indirect(bus, r_addr, v);
                1
            }
            0x20 => {
                // JB bit, rel
                let bit = self.fetch8(bus);
                let rel = self.fetch8(bus);
                if self.read_bit(bus, bit, false) {
                    self.rel_jump(rel);
                }
                4
            }
            0x22 => {
                // RET
                let hi = self.pop(bus) as u16;
                let lo = self.pop(bus) as u16;
                self.pc = (hi << 8) | lo;
                4
            }
            0x23 => {
                // RL A
                self.acc = self.acc.rotate_left(1);
                self.update_parity();
                1
            }
            0x24 => {
                let imm = self.fetch8(bus);
                self.add_acc(imm, false);
                2
            }
            0x25 => {
                let addr = self.fetch8(bus);
                let v = self.read_direct(bus, addr, false);
                self.add_acc(v, false);
                2
            }
            0x26 | 0x27 => {
                let ptr = self.read_indirect(bus, self.r_addr(opcode & 1));
                let v = self.read_indirect(bus, ptr);
                self.add_acc(v, false);
                1
            }
            0x28..=0x2F => {
                let v = self.read_indirect(bus, self.r_addr(opcode & 7));
                self.add_acc(v, false);
                1
            }
            0x30 => {
                // JNB bit, rel
                let bit = self.fetch8(bus);
                let rel = self.fetch8(bus);
                if !self.read_bit(bus, bit, false) {
                    self.rel_jump(rel);
                }
                4
            }
            0x32 => {
                // RETI
                let hi = self.pop(bus) as u16;
                let lo = self.pop(bus) as u16;
                self.pc = (hi << 8) | lo;
                self.active_irq_levels.pop();
                self.irq_inhibit_one = true;
                4
            }
            0x33 => {
                // RLC A
                let old_cy = if self.cy() { 0x01 } else { 0 };
                let new_cy = (self.acc & 0x80) != 0;
                self.acc = (self.acc << 1) | old_cy;
                self.set_cy(new_cy);
                self.update_parity();
                1
            }
            0x34 => {
                let imm = self.fetch8(bus);
                self.add_acc(imm, self.cy());
                2
            }
            0x35 => {
                let addr = self.fetch8(bus);
                let v = self.read_direct(bus, addr, false);
                self.add_acc(v, self.cy());
                2
            }
            0x36 | 0x37 => {
                let ptr = self.read_indirect(bus, self.r_addr(opcode & 1));
                let v = self.read_indirect(bus, ptr);
                self.add_acc(v, self.cy());
                1
            }
            0x38..=0x3F => {
                let v = self.read_indirect(bus, self.r_addr(opcode & 7));
                self.add_acc(v, self.cy());
                1
            }
            0x40 => {
                // JC rel
                let rel = self.fetch8(bus);
                if self.cy() {
                    self.rel_jump(rel);
                }
                3
            }
            0x42 => {
                // ORL direct, A
                let addr = self.fetch8(bus);
                let v = self.read_direct(bus, addr, true) | self.acc;
                self.write_direct(bus, addr, v);
                2
            }
            0x43 => {
                // ORL direct, #data
                let addr = self.fetch8(bus);
                let imm = self.fetch8(bus);
                let v = self.read_direct(bus, addr, true) | imm;
                self.write_direct(bus, addr, v);
                3
            }
            0x44 => {
                self.acc |= self.fetch8(bus);
                self.update_parity();
                2
            }
            0x45 => {
                let addr = self.fetch8(bus);
                self.acc |= self.read_direct(bus, addr, false);
                self.update_parity();
                2
            }
            0x46 | 0x47 => {
                let ptr = self.read_indirect(bus, self.r_addr(opcode & 1));
                self.acc |= self.read_indirect(bus, ptr);
                self.update_parity();
                1
            }
            0x48..=0x4F => {
                self.acc |= self.read_indirect(bus, self.r_addr(opcode & 7));
                self.update_parity();
                1
            }
            0x50 => {
                // JNC rel
                let rel = self.fetch8(bus);
                if !self.cy() {
                    self.rel_jump(rel);
                }
                3
            }
            0x52 => {
                // ANL direct, A
                let addr = self.fetch8(bus);
                let v = self.read_direct(bus, addr, true) & self.acc;
                self.write_direct(bus, addr, v);
                2
            }
            0x53 => {
                // ANL direct, #data
                let addr = self.fetch8(bus);
                let imm = self.fetch8(bus);
                let v = self.read_direct(bus, addr, true) & imm;
                self.write_direct(bus, addr, v);
                3
            }
            0x54 => {
                self.acc &= self.fetch8(bus);
                self.update_parity();
                2
            }
            0x55 => {
                let addr = self.fetch8(bus);
                self.acc &= self.read_direct(bus, addr, false);
                self.update_parity();
                2
            }
            0x56 | 0x57 => {
                let ptr = self.read_indirect(bus, self.r_addr(opcode & 1));
                self.acc &= self.read_indirect(bus, ptr);
                self.update_parity();
                1
            }
            0x58..=0x5F => {
                self.acc &= self.read_indirect(bus, self.r_addr(opcode & 7));
                self.update_parity();
                1
            }
            0x60 => {
                // JZ rel
                let rel = self.fetch8(bus);
                if self.acc == 0 {
                    self.rel_jump(rel);
                }
                3
            }
            0x62 => {
                // XRL direct, A
                let addr = self.fetch8(bus);
                let v = self.read_direct(bus, addr, true) ^ self.acc;
                self.write_direct(bus, addr, v);
                2
            }
            0x63 => {
                // XRL direct, #data
                let addr = self.fetch8(bus);
                let imm = self.fetch8(bus);
                let v = self.read_direct(bus, addr, true) ^ imm;
                self.write_direct(bus, addr, v);
                3
            }
            0x64 => {
                self.acc ^= self.fetch8(bus);
                self.update_parity();
                2
            }
            0x65 => {
                let addr = self.fetch8(bus);
                self.acc ^= self.read_direct(bus, addr, false);
                self.update_parity();
                2
            }
            0x66 | 0x67 => {
                let ptr = self.read_indirect(bus, self.r_addr(opcode & 1));
                self.acc ^= self.read_indirect(bus, ptr);
                self.update_parity();
                1
            }
            0x68..=0x6F => {
                self.acc ^= self.read_indirect(bus, self.r_addr(opcode & 7));
                self.update_parity();
                1
            }
            0x70 => {
                // JNZ rel
                let rel = self.fetch8(bus);
                if self.acc != 0 {
                    self.rel_jump(rel);
                }
                3
            }
            0x72 => {
                // ORL C, bit
                let bit = self.fetch8(bus);
                let v = self.read_bit(bus, bit, false);
                self.set_cy(self.cy() || v);
                2
            }
            0x73 => {
                // JMP @A+DPTR
                self.pc = self.active_dptr().wrapping_add(self.acc as u16);
                3
            }
            0x74 => {
                // MOV A, #data
                self.acc = self.fetch8(bus);
                self.update_parity();
                2
            }
            0x75 => {
                // MOV direct, #data
                let addr = self.fetch8(bus);
                let imm = self.fetch8(bus);
                self.write_direct(bus, addr, imm);
                3
            }
            0x76 | 0x77 => {
                // MOV @Ri, #data
                let imm = self.fetch8(bus);
                let ptr = self.read_indirect(bus, self.r_addr(opcode & 1));
                self.write_indirect(bus, ptr, imm);
                2
            }
            0x78..=0x7F => {
                // MOV Rn, #data
                let imm = self.fetch8(bus);
                let r_addr = self.r_addr(opcode & 7);
                self.write_indirect(bus, r_addr, imm);
                2
            }
            0x80 => {
                // SJMP rel
                let rel = self.fetch8(bus);
                self.rel_jump(rel);
                3
            }
            0x82 => {
                // ANL C, bit
                let bit = self.fetch8(bus);
                let v = self.read_bit(bus, bit, false);
                self.set_cy(self.cy() && v);
                2
            }
            0x83 => {
                // MOVC A, @A+PC
                let addr = self.pc.wrapping_add(self.acc as u16);
                self.acc = bus.read_code(addr);
                self.update_parity();
                3
            }
            0x84 => {
                // DIV AB
                if self.b == 0 {
                    self.set_ov(true);
                } else {
                    let q = self.acc / self.b;
                    let r = self.acc % self.b;
                    self.acc = q;
                    self.b = r;
                    self.set_ov(false);
                }
                self.set_cy(false);
                self.update_parity();
                5
            }
            0x85 => {
                // MOV dst_direct, src_direct  (encoding: 0x85 src dst)
                let src = self.fetch8(bus);
                let dst = self.fetch8(bus);
                let v = self.read_direct(bus, src, false);
                self.write_direct(bus, dst, v);
                3
            }
            0x86 | 0x87 => {
                // MOV direct, @Ri
                let dst = self.fetch8(bus);
                let ptr = self.read_indirect(bus, self.r_addr(opcode & 1));
                let v = self.read_indirect(bus, ptr);
                self.write_direct(bus, dst, v);
                2
            }
            0x88..=0x8F => {
                // MOV direct, Rn
                let dst = self.fetch8(bus);
                let v = self.read_indirect(bus, self.r_addr(opcode & 7));
                self.write_direct(bus, dst, v);
                2
            }
            0x90 => {
                // MOV DPTR, #data16
                let val = self.fetch16_be(bus);
                self.set_active_dptr(val);
                3
            }
            0x92 => {
                // MOV bit, C
                let bit = self.fetch8(bus);
                self.write_bit(bus, bit, self.cy());
                2
            }
            0x93 => {
                // MOVC A, @A+DPTR
                let addr = self.active_dptr().wrapping_add(self.acc as u16);
                self.acc = bus.read_code(addr);
                self.update_parity();
                3
            }
            0x94 => {
                let imm = self.fetch8(bus);
                self.subb_acc(imm);
                2
            }
            0x95 => {
                let addr = self.fetch8(bus);
                let v = self.read_direct(bus, addr, false);
                self.subb_acc(v);
                2
            }
            0x96 | 0x97 => {
                let ptr = self.read_indirect(bus, self.r_addr(opcode & 1));
                let v = self.read_indirect(bus, ptr);
                self.subb_acc(v);
                1
            }
            0x98..=0x9F => {
                let v = self.read_indirect(bus, self.r_addr(opcode & 7));
                self.subb_acc(v);
                1
            }
            0xA0 => {
                // ORL C, /bit
                let bit = self.fetch8(bus);
                let v = self.read_bit(bus, bit, false);
                self.set_cy(self.cy() || !v);
                2
            }
            0xA2 => {
                // MOV C, bit
                let bit = self.fetch8(bus);
                let v = self.read_bit(bus, bit, false);
                self.set_cy(v);
                2
            }
            0xA3 => {
                // INC DPTR
                let next = self.active_dptr().wrapping_add(1);
                self.set_active_dptr(next);
                2
            }
            0xA4 => {
                // MUL AB
                let prod = (self.acc as u16) * (self.b as u16);
                self.acc = (prod & 0xFF) as u8;
                self.b = (prod >> 8) as u8;
                self.set_cy(false);
                self.set_ov(self.b != 0);
                self.update_parity();
                4
            }
            0xA5 => {
                // Undefined opcode in MCS-51
                invalid_opcode = true;
                1
            }
            0xA6 | 0xA7 => {
                // MOV @Ri, direct
                let src = self.fetch8(bus);
                let v = self.read_direct(bus, src, false);
                let ptr = self.read_indirect(bus, self.r_addr(opcode & 1));
                self.write_indirect(bus, ptr, v);
                2
            }
            0xA8..=0xAF => {
                // MOV Rn, direct
                let src = self.fetch8(bus);
                let v = self.read_direct(bus, src, false);
                let r_addr = self.r_addr(opcode & 7);
                self.write_indirect(bus, r_addr, v);
                2
            }
            0xB0 => {
                // ANL C, /bit
                let bit = self.fetch8(bus);
                let v = self.read_bit(bus, bit, false);
                self.set_cy(self.cy() && !v);
                2
            }
            0xB2 => {
                // CPL bit
                let bit = self.fetch8(bus);
                let v = self.read_bit(bus, bit, true);
                self.write_bit(bus, bit, !v);
                2
            }
            0xB3 => {
                // CPL C
                self.set_cy(!self.cy());
                1
            }
            0xB4 => {
                // CJNE A, #data, rel
                let imm = self.fetch8(bus);
                let rel = self.fetch8(bus);
                self.set_cy(self.acc < imm);
                if self.acc != imm {
                    self.rel_jump(rel);
                }
                4
            }
            0xB5 => {
                // CJNE A, direct, rel
                let addr = self.fetch8(bus);
                let rel = self.fetch8(bus);
                let v = self.read_direct(bus, addr, false);
                self.set_cy(self.acc < v);
                if self.acc != v {
                    self.rel_jump(rel);
                }
                4
            }
            0xB6 | 0xB7 => {
                // CJNE @Ri, #data, rel
                let imm = self.fetch8(bus);
                let rel = self.fetch8(bus);
                let ptr = self.read_indirect(bus, self.r_addr(opcode & 1));
                let v = self.read_indirect(bus, ptr);
                self.set_cy(v < imm);
                if v != imm {
                    self.rel_jump(rel);
                }
                4
            }
            0xB8..=0xBF => {
                // CJNE Rn, #data, rel
                let imm = self.fetch8(bus);
                let rel = self.fetch8(bus);
                let v = self.read_indirect(bus, self.r_addr(opcode & 7));
                self.set_cy(v < imm);
                if v != imm {
                    self.rel_jump(rel);
                }
                4
            }
            0xC0 => {
                // PUSH direct
                let addr = self.fetch8(bus);
                let v = self.read_direct(bus, addr, false);
                self.push(bus, v);
                3
            }
            0xC2 => {
                // CLR bit
                let bit = self.fetch8(bus);
                self.write_bit(bus, bit, false);
                2
            }
            0xC3 => {
                // CLR C
                self.set_cy(false);
                1
            }
            0xC4 => {
                // SWAP A
                self.acc = self.acc.rotate_left(4);
                self.update_parity();
                1
            }
            0xC5 => {
                // XCH A, direct
                let addr = self.fetch8(bus);
                let v = self.read_direct(bus, addr, true);
                let old = self.acc;
                self.acc = v;
                self.write_direct(bus, addr, old);
                self.update_parity();
                2
            }
            0xC6 | 0xC7 => {
                // XCH A, @Ri
                let ptr = self.read_indirect(bus, self.r_addr(opcode & 1));
                let v = self.read_indirect(bus, ptr);
                let old = self.acc;
                self.acc = v;
                self.write_indirect(bus, ptr, old);
                self.update_parity();
                1
            }
            0xC8..=0xCF => {
                // XCH A, Rn
                let r_addr = self.r_addr(opcode & 7);
                let v = self.read_indirect(bus, r_addr);
                let old = self.acc;
                self.acc = v;
                self.write_indirect(bus, r_addr, old);
                self.update_parity();
                1
            }
            0xD0 => {
                // POP direct
                let addr = self.fetch8(bus);
                let v = self.pop(bus);
                self.write_direct(bus, addr, v);
                3
            }
            0xD2 => {
                // SETB bit
                let bit = self.fetch8(bus);
                self.write_bit(bus, bit, true);
                2
            }
            0xD3 => {
                // SETB C
                self.set_cy(true);
                1
            }
            0xD4 => {
                // DA A
                let mut a = self.acc as u16;
                let mut cy = self.cy();
                if (a & 0x0F) > 9 || (self.psw & 0x40) != 0 {
                    a += 6;
                    if a > 0xFF {
                        cy = true;
                    }
                }
                if ((a >> 4) & 0x0F) > 9 || cy {
                    a += 0x60;
                    if a > 0xFF {
                        cy = true;
                    }
                }
                self.acc = a as u8;
                self.set_cy(cy);
                self.update_parity();
                1
            }
            0xD5 => {
                // DJNZ direct, rel
                let addr = self.fetch8(bus);
                let rel = self.fetch8(bus);
                let v = self.read_direct(bus, addr, true).wrapping_sub(1);
                self.write_direct(bus, addr, v);
                if v != 0 {
                    self.rel_jump(rel);
                }
                4
            }
            0xD6 | 0xD7 => {
                // XCHD A, @Ri
                let ptr = self.read_indirect(bus, self.r_addr(opcode & 1));
                let v = self.read_indirect(bus, ptr);
                let old_lo = self.acc & 0x0F;
                self.acc = (self.acc & 0xF0) | (v & 0x0F);
                self.write_indirect(bus, ptr, (v & 0xF0) | old_lo);
                self.update_parity();
                1
            }
            0xD8..=0xDF => {
                // DJNZ Rn, rel
                let rel = self.fetch8(bus);
                let r_addr = self.r_addr(opcode & 7);
                let v = self.read_indirect(bus, r_addr).wrapping_sub(1);
                self.write_indirect(bus, r_addr, v);
                if v != 0 {
                    self.rel_jump(rel);
                }
                3
            }
            0xE0 => {
                // MOVX A, @DPTR
                let addr = self.active_dptr();
                self.acc = bus.read_xdata(addr);
                bus.on_watchpoint_xdata(addr, false);
                if (self.xbus_aux & B_DPTR_AUTO_INC) != 0 {
                    self.set_active_dptr(addr.wrapping_add(1));
                }
                self.update_parity();
                3
            }
            0xE2 | 0xE3 => {
                // MOVX A, @Ri (pdata)
                let ri = self.read_indirect(bus, self.r_addr(opcode & 1));
                let addr = self.pdata_addr(bus, ri);
                self.acc = bus.read_xdata(addr);
                bus.on_watchpoint_xdata(addr, false);
                self.update_parity();
                3
            }
            0xE4 => {
                // CLR A
                self.acc = 0;
                self.update_parity();
                1
            }
            0xE5 => {
                // MOV A, direct
                let addr = self.fetch8(bus);
                self.acc = self.read_direct(bus, addr, false);
                self.update_parity();
                2
            }
            0xE6 | 0xE7 => {
                // MOV A, @Ri
                let ptr = self.read_indirect(bus, self.r_addr(opcode & 1));
                self.acc = self.read_indirect(bus, ptr);
                self.update_parity();
                1
            }
            0xE8..=0xEF => {
                // MOV A, Rn
                self.acc = self.read_indirect(bus, self.r_addr(opcode & 7));
                self.update_parity();
                1
            }
            0xF0 => {
                // MOVX @DPTR, A
                let addr = self.active_dptr();
                bus.write_xdata(addr, self.acc);
                bus.on_watchpoint_xdata(addr, true);
                if (self.xbus_aux & B_DPTR_AUTO_INC) != 0 {
                    self.set_active_dptr(addr.wrapping_add(1));
                }
                3
            }
            0xF2 | 0xF3 => {
                // MOVX @Ri, A (pdata)
                let ri = self.read_indirect(bus, self.r_addr(opcode & 1));
                let addr = self.pdata_addr(bus, ri);
                bus.write_xdata(addr, self.acc);
                bus.on_watchpoint_xdata(addr, true);
                3
            }
            0xF4 => {
                // CPL A
                self.acc = !self.acc;
                self.update_parity();
                1
            }
            0xF5 => {
                // MOV direct, A
                let addr = self.fetch8(bus);
                self.write_direct(bus, addr, self.acc);
                2
            }
            0xF6 | 0xF7 => {
                // MOV @Ri, A
                let ptr = self.read_indirect(bus, self.r_addr(opcode & 1));
                self.write_indirect(bus, ptr, self.acc);
                1
            }
            0xF8..=0xFF => {
                // MOV Rn, A
                let r_addr = self.r_addr(opcode & 7);
                self.write_indirect(bus, r_addr, self.acc);
                1
            }
        };

        let cycles = cycles + irq_cycles;

        if self.safe_mod_cycles > 0 {
            self.safe_mod_cycles = self.safe_mod_cycles.saturating_sub(cycles as u16);
        }

        self.cycles = self.cycles.wrapping_add(cycles as u64);
        self.instructions = self.instructions.wrapping_add(1);

        let halted_loop = self.pc == pc_before && matches!(opcode, 0x80 | 0x02 | 0x01 | 0x21 | 0x41 | 0x61 | 0x81 | 0xA1 | 0xC1 | 0xE1);

        StepResult {
            pc_before,
            opcode,
            cycles,
            irq_taken,
            invalid_opcode,
            halted_loop,
        }
    }
}
