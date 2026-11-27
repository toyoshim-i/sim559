use crate::peripherals::gpio::Gpio;
use crate::sfr::*;
use std::collections::VecDeque;

#[derive(Debug, Clone)]
pub struct Uart0 {
    pub scon: u8,
    pub sbuf_rx: u8,
    pub tx_log: Vec<u8>,
    pub rx_queue: VecDeque<u8>,
    pub echo_stdout: bool,

    // TX shift register state
    tx_active: bool,
    tx_shift: u16, // start(0) + 8 data + stop(1)
    tx_bits_left: u8,
    tx_baud_div_acc: u32,
    pub tx_pin_state: bool,

    // RX shift register state
    rx_active: bool,
    rx_shift: u8,
    rx_bits_left: u8,
    rx_baud_div_acc: u32,
    pub rx_pin_state: bool,

    // Fixed-rate clock accumulators for Mode 0 (Fsys/12) and Mode 2 (Fsys/32 or /64)
    mode0_cycle_acc: u32,
    mode2_cycle_acc: u32,
}

impl Default for Uart0 {
    fn default() -> Self {
        Self::new()
    }
}

impl Uart0 {
    pub fn new() -> Self {
        Self {
            scon: 0,
            sbuf_rx: 0,
            tx_log: Vec::new(),
            rx_queue: VecDeque::new(),
            echo_stdout: false,
            tx_active: false,
            tx_shift: 0,
            tx_bits_left: 0,
            tx_baud_div_acc: 0,
            tx_pin_state: true,
            rx_active: false,
            rx_shift: 0,
            rx_bits_left: 0,
            rx_baud_div_acc: 0,
            rx_pin_state: true,
            mode0_cycle_acc: 0,
            mode2_cycle_acc: 0,
        }
    }

    pub fn reset(&mut self) {
        let echo = self.echo_stdout;
        *self = Self::new();
        self.echo_stdout = echo;
    }

    pub fn write_sbuf(&mut self, val: u8) {
        self.tx_log.push(val);
        if self.echo_stdout {
            eprint!("{}", val as char);
        }
        let mode = (self.scon >> 6) & 0x03;
        if mode == 0 {
            self.tx_shift = val as u16;
            self.tx_bits_left = 8;
            self.tx_pin_state = (val & 1) != 0;
        } else {
            // Start 10-bit frame: stop(1) << 9 | data << 1 | start(0)
            self.tx_shift = (1u16 << 9) | ((val as u16) << 1);
            self.tx_bits_left = 10;
            self.tx_pin_state = false; // start bit immediately
        }
        self.tx_baud_div_acc = 0;
        self.tx_active = true;
    }

    pub fn inject_rx(&mut self, data: &[u8]) {
        self.rx_queue.extend(data);
    }

    #[allow(clippy::too_many_arguments)]
    pub fn tick(
        &mut self,
        cycles: u32,
        smod: bool,
        t1_overflows: u32,
        t2_baud_ticks: u32,
        t2_tclk: bool,
        t2_rclk: bool,
        gpio: &mut Gpio,
    ) {
        let mode = (self.scon >> 6) & 0x03;

        let mut mode0_ticks = 0u32;
        if mode == 0 {
            self.mode0_cycle_acc += cycles;
            while self.mode0_cycle_acc >= 12 {
                self.mode0_cycle_acc -= 12;
                mode0_ticks += 1;
            }
        }
        let mut mode2_ticks = 0u32;
        if mode == 2 {
            let div = if smod { 32 } else { 64 };
            self.mode2_cycle_acc += cycles;
            while self.mode2_cycle_acc >= div {
                self.mode2_cycle_acc -= div;
                mode2_ticks += 1;
            }
        }

        let (tx_ticks, tx_bit_ticks) = match mode {
            0 => (mode0_ticks, 1),
            2 => (mode2_ticks, 1),
            _ if t2_tclk => (t2_baud_ticks, 16),
            _ => (t1_overflows, if smod { 16 } else { 32 }),
        };

        let (rx_ticks, rx_bit_ticks) = match mode {
            0 => (mode0_ticks, 1),
            2 => (mode2_ticks, 1),
            _ if t2_rclk => (t2_baud_ticks, 16),
            _ => (t1_overflows, if smod { 16 } else { 32 }),
        };

        // Advance TX
        if self.tx_active {
            self.tx_baud_div_acc += tx_ticks;
            while self.tx_baud_div_acc >= tx_bit_ticks && self.tx_active {
                self.tx_baud_div_acc -= tx_bit_ticks;
                self.tx_shift >>= 1;
                self.tx_bits_left -= 1;
                if self.tx_bits_left == 0 {
                    self.tx_active = false;
                    self.tx_pin_state = true;
                    self.scon |= 0x02; // TI
                } else {
                    self.tx_pin_state = (self.tx_shift & 1) != 0;
                }
            }
        } else {
            self.tx_pin_state = true;
        }

        // Advance RX
        if !self.rx_active {
            if let Some(byte) = self.rx_queue.pop_front() {
                self.rx_shift = byte;
                self.rx_bits_left = if mode == 0 { 8 } else { 10 };
                self.rx_baud_div_acc = 0;
                self.rx_active = true;
                self.rx_pin_state = if mode == 0 { (byte & 1) != 0 } else { false };
            } else {
                self.rx_pin_state = true;
            }
        }
        if self.rx_active {
            self.rx_baud_div_acc += rx_ticks;
            while self.rx_baud_div_acc >= rx_bit_ticks && self.rx_active {
                self.rx_baud_div_acc -= rx_bit_ticks;
                self.rx_bits_left -= 1;
                if self.rx_bits_left == 0 {
                    self.rx_active = false;
                    self.rx_pin_state = true;
                    if (self.scon & 0x10) != 0 {
                        // REN enabled
                        self.sbuf_rx = self.rx_shift;
                        self.scon |= 0x01; // RI
                    }
                } else if mode != 0 && self.rx_bits_left == 1 {
                    self.rx_pin_state = true; // stop bit
                } else {
                    let total_data = if mode == 0 { 8 } else { 9 };
                    let bit_idx = total_data - self.rx_bits_left;
                    self.rx_pin_state = ((self.rx_shift >> bit_idx) & 1) != 0;
                }
            }
        }

        // Drive TXD pin if port output direction is configured or UART0 active
        let alt = (gpio.pin_func & B_UART0_PIN_X) != 0;
        let (tx_port, tx_pin) = if alt { (0, 3) } else { (3, 1) };
        if self.tx_active {
            gpio.set_alt_out(tx_port, tx_pin, Some(self.tx_pin_state));
        }
    }

    pub fn is_tx_busy(&self) -> bool {
        self.tx_active
    }

    pub fn is_rx_busy(&self) -> bool {
        self.rx_active
    }

    pub fn irq_pending(&self) -> bool {
        (self.scon & 0x03) != 0
    }
}

#[derive(Debug, Clone)]
pub struct Uart1 {
    pub ier: u8,
    pub fcr: u8,
    pub lcr: u8,
    pub mcr: u8,
    pub lsr: u8,
    pub msr: u8,
    pub addr: u8,
    pub dll: u8,
    pub dlm: u8,
    pub div: u8,

    pub tx_fifo: VecDeque<u8>,
    pub rx_fifo: VecDeque<u8>,
    pub tx_log: Vec<u8>,
    pub echo_stdout: bool,

    tx_active: bool,
    tx_shift: u16,
    tx_bits_left: u8,
    tx_cycle_acc: u32,
    pub tx_pin_state: bool,

    rx_active: bool,
    rx_shift: u8,
    rx_bits_left: u8,
    rx_cycle_acc: u32,
    pub rx_pin_state: bool,
    rx_inject_queue: VecDeque<u8>,
}

impl Default for Uart1 {
    fn default() -> Self {
        Self::new()
    }
}

impl Uart1 {
    pub fn new() -> Self {
        Self {
            ier: 0,
            fcr: 0,
            lcr: 0,
            mcr: 0,
            lsr: 0x60, // T_ALL_EMP | T_FIFO_EMP
            msr: 0,
            addr: 0xFF,
            dll: 1,
            dlm: 0,
            div: 1,
            tx_fifo: VecDeque::new(),
            rx_fifo: VecDeque::new(),
            tx_log: Vec::new(),
            echo_stdout: false,
            tx_active: false,
            tx_shift: 0,
            tx_bits_left: 0,
            tx_cycle_acc: 0,
            tx_pin_state: true,
            rx_active: false,
            rx_shift: 0,
            rx_bits_left: 0,
            rx_cycle_acc: 0,
            rx_pin_state: true,
            rx_inject_queue: VecDeque::new(),
        }
    }

    pub fn reset(&mut self) {
        let echo = self.echo_stdout;
        *self = Self::new();
        self.echo_stdout = echo;
    }

    pub fn inject_rx(&mut self, data: &[u8]) {
        self.rx_inject_queue.extend(data);
    }

    fn fifo_cap(&self) -> usize {
        if (self.fcr & 0x01) != 0 {
            8
        } else {
            1
        }
    }

    fn rx_trigger_level(&self) -> usize {
        if (self.fcr & 0x01) == 0 {
            return 1;
        }
        match (self.fcr >> 6) & 0x03 {
            0 => 1,
            1 => 2,
            2 => 4,
            _ => 7,
        }
    }

    fn cycles_per_bit(&self) -> u32 {
        let divisor = u16::from_le_bytes([self.dll, self.dlm]).max(1) as u32;
        let div = (self.div as u32).max(1);
        (div * divisor * 8).max(1)
    }

    pub fn tick(&mut self, cycles: u32, gpio: &mut Gpio) {
        let cpb = self.cycles_per_bit();

        if !self.tx_active && !self.tx_fifo.is_empty() {
            let byte = self.tx_fifo.pop_front().unwrap();
            self.tx_shift = (1u16 << 9) | ((byte as u16) << 1);
            self.tx_bits_left = 10;
            self.tx_cycle_acc = 0;
            self.tx_active = true;
            self.tx_pin_state = false;
            if (self.mcr & 0x10) != 0 {
                // Loopback mode
                self.rx_inject_queue.push_back(byte);
            }
        }

        if self.tx_active {
            self.tx_cycle_acc += cycles;
            while self.tx_cycle_acc >= cpb && self.tx_active {
                self.tx_cycle_acc -= cpb;
                self.tx_shift >>= 1;
                self.tx_bits_left -= 1;
                if self.tx_bits_left == 0 {
                    self.tx_active = false;
                    self.tx_pin_state = true;
                    if let Some(next_b) = self.tx_fifo.pop_front() {
                        self.tx_shift = (1u16 << 9) | ((next_b as u16) << 1);
                        self.tx_bits_left = 10;
                        self.tx_active = true;
                        self.tx_pin_state = false;
                        if (self.mcr & 0x10) != 0 {
                            self.rx_inject_queue.push_back(next_b);
                        }
                    }
                } else {
                    self.tx_pin_state = (self.tx_shift & 1) != 0;
                }
            }
        } else {
            self.tx_pin_state = true;
        }

        // RX
        if !self.rx_active {
            if let Some(byte) = self.rx_inject_queue.pop_front() {
                self.rx_shift = byte;
                self.rx_bits_left = 10;
                self.rx_cycle_acc = 0;
                self.rx_active = true;
                self.rx_pin_state = false;
            } else {
                self.rx_pin_state = true;
            }
        }
        if self.rx_active {
            self.rx_cycle_acc += cycles;
            while self.rx_cycle_acc >= cpb && self.rx_active {
                self.rx_cycle_acc -= cpb;
                self.rx_bits_left -= 1;
                if self.rx_bits_left == 0 {
                    self.rx_active = false;
                    self.rx_pin_state = true;
                    if self.rx_fifo.len() < self.fifo_cap() {
                        self.rx_fifo.push_back(self.rx_shift);
                    } else {
                        self.lsr |= 0x02; // overrun
                    }
                } else if self.rx_bits_left == 1 {
                    self.rx_pin_state = true;
                } else {
                    let bit_idx = 9 - self.rx_bits_left;
                    self.rx_pin_state = ((self.rx_shift >> bit_idx) & 1) != 0;
                }
            }
        }

        // Update LSR flags
        if self.rx_fifo.is_empty() {
            self.lsr &= !0x01;
        } else {
            self.lsr |= 0x01;
        }
        if self.tx_fifo.is_empty() {
            self.lsr |= 0x20;
            if !self.tx_active {
                self.lsr |= 0x40;
            } else {
                self.lsr &= !0x40;
            }
        } else {
            self.lsr &= !0x60;
        }

        if self.tx_active {
            let pin_mod = (self.ier >> 4) & 0x03;
            match pin_mod {
                1 => gpio.set_alt_out(4, 4, Some(self.tx_pin_state)),
                2 | 3 => gpio.set_alt_out(2, 7, Some(self.tx_pin_state)),
                _ => {}
            }
        }
    }

    pub fn iir(&self) -> u8 {
        let fifo_flag = if (self.fcr & 0x01) != 0 { 0xC0 } else { 0x00 };
        if (self.ier & 0x04) != 0 && (self.lsr & 0x1E) != 0 {
            return fifo_flag | 0x06;
        }
        if (self.ier & 0x01) != 0 && self.rx_fifo.len() >= self.rx_trigger_level() {
            return fifo_flag | 0x04;
        }
        if (self.ier & 0x02) != 0 && self.tx_fifo.is_empty() {
            return fifo_flag | 0x02;
        }
        if (self.ier & 0x08) != 0 && (self.msr & 0x0F) != 0 {
            return fifo_flag;
        }
        fifo_flag | 0x01
    }

    pub fn irq_pending(&self) -> bool {
        (self.mcr & 0x08) != 0 && (self.iir() & 0x01) == 0
    }

    pub fn read_sfr(&mut self, addr: u8) -> Option<u8> {
        let dlab = (self.lcr & 0x80) != 0;
        Some(match addr {
            SER1_IER => {
                if dlab {
                    self.dlm
                } else {
                    self.ier
                }
            }
            SER1_IIR => self.iir(),
            SER1_LCR => self.lcr,
            SER1_MCR => self.mcr,
            SER1_LSR => {
                let v = self.lsr;
                self.lsr &= !0x9E; // clear error flags on read
                v
            }
            SER1_MSR => {
                let v = self.msr;
                self.msr &= !0x0F;
                v
            }
            SER1_ADDR => {
                if dlab {
                    self.div
                } else {
                    self.addr
                }
            }
            SER1_FIFO => {
                if dlab {
                    self.dll
                } else {
                    let b = self.rx_fifo.pop_front().unwrap_or(0);
                    if self.rx_fifo.is_empty() {
                        self.lsr &= !0x01;
                    }
                    b
                }
            }
            _ => return None,
        })
    }

    pub fn write_sfr(&mut self, addr: u8, val: u8) -> bool {
        let dlab = (self.lcr & 0x80) != 0;
        match addr {
            SER1_IER => {
                if dlab {
                    self.dlm = val;
                } else if (val & 0x80) != 0 {
                    let echo = self.echo_stdout;
                    *self = Self::new();
                    self.echo_stdout = echo;
                } else {
                    self.ier = val;
                }
            }
            SER1_FCR => {
                self.fcr = val & 0xC1;
                if (val & 0x02) != 0 {
                    self.rx_fifo.clear();
                    self.lsr &= !0x01;
                }
                if (val & 0x04) != 0 {
                    self.tx_fifo.clear();
                    self.lsr |= 0x60;
                }
            }
            SER1_LCR => self.lcr = val,
            SER1_MCR => self.mcr = val,
            SER1_ADDR => {
                if dlab {
                    self.div = val;
                } else {
                    self.addr = val;
                }
            }
            SER1_FIFO => {
                if dlab {
                    self.dll = val;
                } else {
                    self.tx_log.push(val);
                    if self.echo_stdout {
                        eprint!("{}", val as char);
                    }
                    if self.tx_fifo.len() < self.fifo_cap() {
                        self.tx_fifo.push_back(val);
                    }
                    self.lsr &= !0x60;
                }
            }
            _ => return false,
        }
        true
    }
}
