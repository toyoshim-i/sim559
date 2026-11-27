use serde::Serialize;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum PinDrive {
    Floating,
    Low,
    High,
}

impl PinDrive {
    pub fn from_str_opt(s: &str) -> Option<Self> {
        match s.to_ascii_lowercase().as_str() {
            "floating" | "float" | "z" | "highz" | "high-z" => Some(Self::Floating),
            "low" | "0" | "gnd" => Some(Self::Low),
            "high" | "1" | "vcc" | "vdd" => Some(Self::High),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum LogicLevel {
    Low,
    High,
    HighZ,
}

impl LogicLevel {
    pub fn to_bool(self) -> bool {
        matches!(self, Self::High)
    }

    pub fn to_vcd_char(self) -> char {
        match self {
            Self::Low => '0',
            Self::High => '1',
            Self::HighZ => 'z',
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PortRegs {
    pub latch: u8,
    pub dir: u8,
    pub pu: u8,
}

impl Default for PortRegs {
    fn default() -> Self {
        Self {
            latch: 0xFF,
            dir: 0x00,
            pu: 0xFF,
        }
    }
}

#[derive(Debug, Clone, Copy, Default)]
pub struct PinEdges {
    pub t0_falling: bool,
    pub t1_falling: bool,
    pub cap1: (bool, bool),
    pub cap2: (bool, bool),
    pub cap3: (bool, bool),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GpioCpuRegsSnapshot {
    pub ports: [PortRegs; 4],
    pub p4_out: u8,
    pub p4_dir: u8,
    pub p4_pu: u8,
    pub port_cfg: u8,
    pub pin_func: u8,
    pub p4_cfg: u8,
    pub p1_ie: u8,
    pub gpio_ie: u8,
}

#[derive(Debug, Clone)]
pub struct Gpio {
    pub ports: [PortRegs; 4],
    pub p4_out: u8,
    pub p4_dir: u8,
    pub p4_pu: u8,
    pub p4_cfg: u8,
    pub p1_ie: u8,
    pub port_cfg: u8,
    pub pin_func: u8,
    pub gpio_ie: u8,

    pub external: [[PinDrive; 8]; 6],
    pub alt_out: [[Option<bool>; 8]; 6],

    pub io_int_act: bool,
    pub gpio_irq_pending: bool,
    pub int0_irq_pending: bool,
    pub int1_irq_pending: bool,

    // USB line input bits reflected on P5_IN
    pub usb_dp_in: bool,
    pub usb_dm_in: bool,
    pub usb_hp_in: bool,
    pub usb_hm_in: bool,

    prev_pins: [[bool; 8]; 6],
}

impl Default for Gpio {
    fn default() -> Self {
        Self::new()
    }
}

impl Gpio {
    pub fn new() -> Self {
        let mut g = Self {
            ports: [PortRegs::default(); 4],
            p4_out: 0xFF,
            p4_dir: 0x00,
            p4_pu: 0xFF,
            p4_cfg: 0x00,
            p1_ie: 0xFF,
            port_cfg: 0x00,
            pin_func: 0x00,
            gpio_ie: 0x00,
            external: [[PinDrive::Floating; 8]; 6],
            alt_out: [[None; 8]; 6],
            io_int_act: false,
            gpio_irq_pending: false,
            int0_irq_pending: false,
            int1_irq_pending: false,
            usb_dp_in: false,
            usb_dm_in: false,
            usb_hp_in: false,
            usb_hm_in: false,
            prev_pins: [[true; 8]; 6],
        };
        g.prev_pins[5] = [false; 8];
        g
    }

    pub fn reset(&mut self) {
        let ext = self.external;
        *self = Self::new();
        self.external = ext;
    }

    pub fn cpu_regs_snapshot(&self) -> GpioCpuRegsSnapshot {
        GpioCpuRegsSnapshot {
            ports: self.ports,
            p4_out: self.p4_out,
            p4_dir: self.p4_dir,
            p4_pu: self.p4_pu,
            port_cfg: self.port_cfg,
            pin_func: self.pin_func,
            p4_cfg: self.p4_cfg,
            p1_ie: self.p1_ie,
            gpio_ie: self.gpio_ie,
        }
    }

    pub fn restore_cpu_regs(&mut self, snap: GpioCpuRegsSnapshot) {
        self.ports = snap.ports;
        self.p4_out = snap.p4_out;
        self.p4_dir = snap.p4_dir;
        self.p4_pu = snap.p4_pu;
        self.port_cfg = snap.port_cfg;
        self.pin_func = snap.pin_func;
        self.p4_cfg = snap.p4_cfg;
        self.p1_ie = snap.p1_ie;
        self.gpio_ie = snap.gpio_ie;
    }

    pub fn clear_alt_outputs(&mut self) {
        self.alt_out = [[None; 8]; 6];
    }

    pub fn set_alt_out(&mut self, port: usize, pin: usize, val: Option<bool>) {
        if port < 6 && pin < 8 {
            self.alt_out[port][pin] = val;
        }
    }

    pub fn set_external(&mut self, port: u8, pin: u8, drive: PinDrive) {
        if (port as usize) < 6 && (pin as usize) < 8 {
            self.external[port as usize][pin as usize] = drive;
        }
    }

    pub fn resolve_pin(&self, port: u8, pin: u8) -> LogicLevel {
        let p = port as usize;
        let b = pin as usize;
        if p >= 6 || b >= 8 {
            return LogicLevel::HighZ;
        }

        if let Some(alt) = self.alt_out[p][b] {
            return if alt {
                LogicLevel::High
            } else {
                LogicLevel::Low
            };
        }

        let ext = self.external[p][b];

        if p < 4 {
            let regs = &self.ports[p];
            let mask = 1u8 << b;
            let dir = (regs.dir & mask) != 0;
            let latch = (regs.latch & mask) != 0;
            let pu = (regs.pu & mask) != 0;
            let oc = (self.port_cfg & (1 << p)) != 0;

            if !oc {
                if dir {
                    // Push-pull output
                    return if latch {
                        LogicLevel::High
                    } else {
                        LogicLevel::Low
                    };
                }
                // Input mode
                match ext {
                    PinDrive::Low => LogicLevel::Low,
                    PinDrive::High => LogicLevel::High,
                    PinDrive::Floating => {
                        if pu {
                            LogicLevel::High
                        } else {
                            LogicLevel::HighZ
                        }
                    }
                }
            } else {
                // Open-drain / quasi-bidirectional
                if !latch {
                    return LogicLevel::Low;
                }
                match ext {
                    PinDrive::Low => LogicLevel::Low,
                    PinDrive::High => LogicLevel::High,
                    PinDrive::Floating => {
                        if pu {
                            LogicLevel::High
                        } else {
                            LogicLevel::HighZ
                        }
                    }
                }
            }
        } else if p == 4 {
            let mask = 1u8 << b;
            let dir = (self.p4_dir & mask) != 0;
            let out = (self.p4_out & mask) != 0;
            let pu = (self.p4_pu & mask) != 0;
            if dir {
                return if out {
                    LogicLevel::High
                } else {
                    LogicLevel::Low
                };
            }
            match ext {
                PinDrive::Low => LogicLevel::Low,
                PinDrive::High => LogicLevel::High,
                PinDrive::Floating => {
                    if pu {
                        LogicLevel::High
                    } else {
                        LogicLevel::HighZ
                    }
                }
            }
        } else {
            // Port 5 (input-only)
            match ext {
                PinDrive::Low => LogicLevel::Low,
                PinDrive::High => LogicLevel::High,
                PinDrive::Floating => match b {
                    0 => if self.usb_dm_in { LogicLevel::High } else { LogicLevel::Low },
                    1 => if self.usb_dp_in { LogicLevel::High } else { LogicLevel::Low },
                    4 => if self.usb_hm_in { LogicLevel::High } else { LogicLevel::Low },
                    5 => if self.usb_hp_in { LogicLevel::High } else { LogicLevel::Low },
                    6 => if self.io_int_act { LogicLevel::High } else { LogicLevel::Low },
                    7 => LogicLevel::Low, // RST
                    _ => LogicLevel::Low,
                },
            }
        }
    }

    pub fn read_port_pins(&self, port: u8) -> u8 {
        let mut val = 0u8;
        for bit in 0..8 {
            if self.resolve_pin(port, bit).to_bool() {
                val |= 1 << bit;
            }
        }
        if port == 1 {
            val &= self.p1_ie;
        }
        val
    }

    pub fn read_port_latch(&self, port: u8) -> u8 {
        match port {
            0..=3 => self.ports[port as usize].latch,
            4 => self.p4_out,
            5 => self.read_p5_in(),
            _ => 0,
        }
    }

    pub fn read_p5_in(&self) -> u8 {
        let mut v = 0u8;
        for bit in [0u8, 1, 4, 5, 7] {
            if self.resolve_pin(5, bit).to_bool() {
                v |= 1 << bit;
            }
        }
        if self.io_int_act {
            v |= 0x40;
        }
        // Bits 3:2 reflect P4_CFG (bSPI0_PIN_X | bP4_DRV)
        v |= self.p4_cfg & 0x0C;
        v
    }

    pub fn snapshot_pins(&self) -> [[LogicLevel; 8]; 6] {
        let mut out = [[LogicLevel::Low; 8]; 6];
        for (p, port_pins) in out.iter_mut().enumerate() {
            for (b, slot) in port_pins.iter_mut().enumerate() {
                *slot = self.resolve_pin(p as u8, b as u8);
            }
        }
        out
    }

    /// Sample pin transitions for external interrupts (INT0/INT1/GPIO_IE) and timer/capture edge feeds.
    pub fn sample_edges(&mut self, tcon: &mut u8, uart1_pin_mod: u8) -> PinEdges {
        let mut cur = [[false; 8]; 6];
        for (p, port_cur) in cur.iter_mut().enumerate() {
            for (b, slot) in port_cur.iter_mut().enumerate() {
                *slot = self.resolve_pin(p as u8, b as u8).to_bool();
            }
        }

        // INT0 = P3.2, INT1 = P3.3
        let int0_now = cur[3][2];
        let int0_prev = self.prev_pins[3][2];
        if (*tcon & 0x01) != 0 {
            // IT0 = 1: falling edge
            if int0_prev && !int0_now {
                *tcon |= 0x02; // IE0
                self.int0_irq_pending = true;
            }
        } else if !int0_now {
            *tcon |= 0x02;
            self.int0_irq_pending = true;
        } else {
            *tcon &= !0x02;
            self.int0_irq_pending = false;
        }

        let int1_now = cur[3][3];
        let int1_prev = self.prev_pins[3][3];
        if (*tcon & 0x04) != 0 {
            // IT1 = 1: falling edge
            if int1_prev && !int1_now {
                *tcon |= 0x08; // IE1
                self.int1_irq_pending = true;
            }
        } else if !int1_now {
            *tcon |= 0x08;
            self.int1_irq_pending = true;
        } else {
            *tcon &= !0x08;
            self.int1_irq_pending = false;
        }

        // GPIO_IE interrupts
        let edge_mode = (self.gpio_ie & 0x80) != 0;
        let rxd0_p = if (self.pin_func & 0x10) != 0 { (0, 2) } else { (3, 0) };
        let rxd1_p = if uart1_pin_mod == 1 { (4, 0) } else { (2, 6) };
        let checks = [
            (0x01, rxd0_p.0, rxd0_p.1, false),
            (0x02, 4usize, 1usize, false),
            (0x04, 5, 7, true),
            (0x08, 0, 3, false),
            (0x10, 1, 4, false),
            (0x20, 5, 5, true),
            (0x40, rxd1_p.0, rxd1_p.1, false),
        ];

        let mut any_gpio_trigger = false;
        for &(mask, p, b, active_high) in &checks {
            if (self.gpio_ie & mask) == 0 {
                continue;
            }
            let now = cur[p][b];
            let prev = self.prev_pins[p][b];
            let triggered = if edge_mode {
                if active_high { !prev && now } else { prev && !now }
            } else if active_high {
                now
            } else {
                !now
            };
            if triggered {
                any_gpio_trigger = true;
            }
        }
        self.io_int_act = any_gpio_trigger;
        if any_gpio_trigger {
            self.gpio_irq_pending = true;
        } else if !edge_mode {
            self.gpio_irq_pending = false;
        }

        let t0_falling = self.prev_pins[3][4] && !cur[3][4];
        let t1_falling = self.prev_pins[3][5] && !cur[3][5];

        let cap1_now = cur[1][0];
        let cap1_prev = self.prev_pins[1][0];
        let cap2_pin = if (self.pin_func & 0x20) != 0 { (2, 5) } else { (1, 1) };
        let cap2_now = cur[cap2_pin.0][cap2_pin.1];
        let cap2_prev = self.prev_pins[cap2_pin.0][cap2_pin.1];
        let cap3_pin = if (self.pin_func & 0x40) != 0 { (4, 2) } else { (1, 2) };
        let cap3_now = cur[cap3_pin.0][cap3_pin.1];
        let cap3_prev = self.prev_pins[cap3_pin.0][cap3_pin.1];

        self.prev_pins = cur;

        PinEdges {
            t0_falling,
            t1_falling,
            cap1: (!cap1_prev && cap1_now, cap1_prev && !cap1_now),
            cap2: (!cap2_prev && cap2_now, cap2_prev && !cap2_now),
            cap3: (!cap3_prev && cap3_now, cap3_prev && !cap3_now),
        }
    }
}
