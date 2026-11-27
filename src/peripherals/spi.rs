use crate::peripherals::gpio::Gpio;
use crate::sfr::*;
use std::collections::VecDeque;

#[derive(Debug, Clone)]
pub struct Spi0 {
    pub stat: u8,
    pub ctrl: u8,
    pub ck_se: u8,
    pub setup: u8,

    pub tx_log: Vec<u8>,
    pub rx_queue: VecDeque<u8>,
    pub rx_fifo: VecDeque<u8>,
    pub loopback: bool,

    active: bool,
    tx_byte: u8,
    rx_byte: u8,
    bits_left: u8,
    phase: bool,
    cycle_acc: u32,
    pub sck_state: bool,
    pub mosi_state: bool,
    pub miso_state: bool,
}

impl Default for Spi0 {
    fn default() -> Self {
        Self::new()
    }
}

impl Spi0 {
    pub fn new() -> Self {
        Self {
            stat: 0x08, // S0_FREE
            ctrl: 0,
            ck_se: 2,
            setup: 0,
            tx_log: Vec::new(),
            rx_queue: VecDeque::new(),
            rx_fifo: VecDeque::new(),
            loopback: false,
            active: false,
            tx_byte: 0,
            rx_byte: 0,
            bits_left: 0,
            phase: false,
            cycle_acc: 0,
            sck_state: false,
            mosi_state: false,
            miso_state: false,
        }
    }

    pub fn reset(&mut self) {
        let lb = self.loopback;
        *self = Self::new();
        self.loopback = lb;
    }

    pub fn start_transfer(&mut self, byte: u8) {
        self.tx_log.push(byte);
        self.tx_byte = byte;
        self.rx_byte = if self.loopback {
            byte
        } else {
            self.rx_queue.pop_front().unwrap_or(0xFF)
        };
        self.bits_left = 8;
        self.phase = false;
        self.cycle_acc = 0;
        self.active = true;
        self.stat &= !0x08; // clear S0_FREE
        let mode3 = (self.ctrl & 0x08) != 0;
        self.sck_state = mode3;
        let lsb_first = (self.setup & 0x08) != 0;
        self.mosi_state = if lsb_first {
            (byte & 1) != 0
        } else {
            (byte & 0x80) != 0
        };
        self.miso_state = if lsb_first {
            (self.rx_byte & 1) != 0
        } else {
            (self.rx_byte & 0x80) != 0
        };
    }

    pub fn tick(&mut self, cycles: u32, gpio: &mut Gpio) {
        let mode3 = (self.ctrl & 0x08) != 0;
        if self.active {
            let half_period = (self.ck_se as u32 / 2).max(1);
            self.cycle_acc += cycles;
            while self.cycle_acc >= half_period && self.active {
                self.cycle_acc -= half_period;
                self.phase = !self.phase;
                if self.phase {
                    // Leading edge
                    self.sck_state = !mode3;
                } else {
                    // Trailing edge: advance bit
                    self.sck_state = mode3;
                    self.bits_left -= 1;
                    if self.bits_left == 0 {
                        self.active = false;
                        self.stat |= 0x08; // S0_FREE
                        self.stat |= 0x10; // S0_IF_BYTE
                        if self.rx_fifo.len() < 2 {
                            self.rx_fifo.push_back(self.rx_byte);
                        } else {
                            self.stat |= 0x40; // S0_IF_OV
                        }
                        self.update_fifo_cnt();
                    } else {
                        let lsb_first = (self.setup & 0x08) != 0;
                        let bit_idx = if lsb_first {
                            8 - self.bits_left
                        } else {
                            self.bits_left - 1
                        };
                        self.mosi_state = ((self.tx_byte >> bit_idx) & 1) != 0;
                        self.miso_state = ((self.rx_byte >> bit_idx) & 1) != 0;
                    }
                }
            }
        } else {
            self.sck_state = mode3;
        }

        let alt = (gpio.p4_cfg & B_SPI0_PIN_X) != 0;
        if (self.ctrl & 0x20) != 0 {
            let (p, b) = if alt { (4, 7) } else { (1, 7) };
            gpio.set_alt_out(p, b, Some(self.sck_state));
        }
        if (self.ctrl & 0x40) != 0 && (self.ctrl & 0x04) == 0 {
            gpio.set_alt_out(1, 5, Some(self.mosi_state));
        }
    }

    fn update_fifo_cnt(&mut self) {
        let cnt = (self.rx_fifo.len().min(3) as u8) & 0x03;
        self.stat = (self.stat & !0x03) | cnt;
    }

    pub fn irq_pending(&self) -> bool {
        let byte_irq = (self.setup & 0x10) != 0 && (self.stat & 0x10) != 0;
        let first_irq = (self.setup & 0x20) != 0 && (self.stat & 0x20) != 0;
        let ov_irq = (self.setup & 0x40) != 0 && (self.stat & 0x40) != 0;
        byte_irq || first_irq || ov_irq
    }

    pub fn read_sfr(&mut self, addr: u8) -> Option<u8> {
        Some(match addr {
            SPI0_STAT => self.stat,
            SPI0_DATA => {
                if (self.ctrl & 0x01) != 0 {
                    self.stat &= !0x10; // bS0_AUTO_IF
                }
                let val = self.rx_fifo.pop_front().unwrap_or(self.rx_byte);
                self.update_fifo_cnt();
                if (self.ctrl & 0x10) != 0 && (self.ctrl & 0x01) != 0 {
                    // Master read mode triggers next transfer on FIFO read
                    self.start_transfer(0xFF);
                }
                val
            }
            SPI0_CTRL => self.ctrl,
            SPI0_CK_SE => self.ck_se,
            SPI0_SETUP => self.setup,
            _ => return None,
        })
    }

    pub fn write_sfr(&mut self, addr: u8, val: u8) -> bool {
        match addr {
            SPI0_STAT => {
                // Write 1 to clear bits 6, 5, 4
                self.stat &= !(val & 0x70);
            }
            SPI0_DATA => {
                if (self.ctrl & 0x01) != 0 {
                    self.stat &= !0x10;
                }
                self.start_transfer(val);
            }
            SPI0_CTRL => {
                self.ctrl = val;
                if (val & 0x02) != 0 {
                    self.rx_fifo.clear();
                    self.active = false;
                    self.stat |= 0x08;
                    self.update_fifo_cnt();
                }
            }
            SPI0_CK_SE => self.ck_se = val,
            SPI0_SETUP => self.setup = val,
            _ => return false,
        }
        true
    }
}

#[derive(Debug, Clone)]
pub struct Spi1 {
    pub stat: u8,
    pub ctrl: u8,
    pub ck_se: u8,

    pub tx_log: Vec<u8>,
    pub rx_queue: VecDeque<u8>,
    pub loopback: bool,

    active: bool,
    tx_byte: u8,
    rx_byte: u8,
    bits_left: u8,
    phase: bool,
    cycle_acc: u32,
    pub sck_state: bool,
    pub mosi_state: bool,
    pub miso_state: bool,
}

impl Default for Spi1 {
    fn default() -> Self {
        Self::new()
    }
}

impl Spi1 {
    pub fn new() -> Self {
        Self {
            stat: 0x08,
            ctrl: 0,
            ck_se: 2,
            tx_log: Vec::new(),
            rx_queue: VecDeque::new(),
            loopback: false,
            active: false,
            tx_byte: 0,
            rx_byte: 0,
            bits_left: 0,
            phase: false,
            cycle_acc: 0,
            sck_state: false,
            mosi_state: false,
            miso_state: false,
        }
    }

    pub fn reset(&mut self) {
        let lb = self.loopback;
        *self = Self::new();
        self.loopback = lb;
    }

    pub fn start_transfer(&mut self, byte: u8) {
        self.tx_log.push(byte);
        self.tx_byte = byte;
        self.rx_byte = if self.loopback {
            byte
        } else {
            self.rx_queue.pop_front().unwrap_or(0xFF)
        };
        self.bits_left = 8;
        self.phase = false;
        self.cycle_acc = 0;
        self.active = true;
        self.stat &= !0x08;
        let mode3 = (self.ctrl & 0x08) != 0;
        self.sck_state = mode3;
        self.mosi_state = (byte & 0x80) != 0;
        self.miso_state = (self.rx_byte & 0x80) != 0;
    }

    pub fn tick(&mut self, cycles: u32, gpio: &mut Gpio) {
        let mode3 = (self.ctrl & 0x08) != 0;
        if self.active {
            let half_period = (self.ck_se as u32 / 2).max(1);
            self.cycle_acc += cycles;
            while self.cycle_acc >= half_period && self.active {
                self.cycle_acc -= half_period;
                self.phase = !self.phase;
                if self.phase {
                    self.sck_state = !mode3;
                } else {
                    self.sck_state = mode3;
                    self.bits_left -= 1;
                    if self.bits_left == 0 {
                        self.active = false;
                        self.stat |= 0x08 | 0x10;
                    } else {
                        let bit_idx = self.bits_left - 1;
                        self.mosi_state = ((self.tx_byte >> bit_idx) & 1) != 0;
                        self.miso_state = ((self.rx_byte >> bit_idx) & 1) != 0;
                    }
                }
            }
        } else {
            self.sck_state = mode3;
        }

        if (self.ctrl & 0x20) != 0 {
            gpio.set_alt_out(2, 3, Some(self.sck_state));
            if (self.ctrl & 0x04) == 0 {
                gpio.set_alt_out(2, 1, Some(self.mosi_state));
            }
        }
    }

    pub fn read_sfr(&mut self, addr: u8) -> Option<u8> {
        Some(match addr {
            SPI1_STAT => self.stat,
            SPI1_DATA => {
                if (self.ctrl & 0x01) != 0 {
                    self.stat &= !0x10;
                }
                let v = self.rx_byte;
                if (self.ctrl & 0x10) != 0 && (self.ctrl & 0x01) != 0 {
                    self.start_transfer(0xFF);
                }
                v
            }
            SPI1_CTRL => self.ctrl,
            SPI1_CK_SE => self.ck_se,
            _ => return None,
        })
    }

    pub fn write_sfr(&mut self, addr: u8, val: u8) -> bool {
        match addr {
            SPI1_STAT => self.stat &= !(val & 0x10),
            SPI1_DATA => {
                if (self.ctrl & 0x01) != 0 {
                    self.stat &= !0x10;
                }
                self.start_transfer(val);
            }
            SPI1_CTRL => {
                self.ctrl = val;
                if (val & 0x02) != 0 {
                    self.active = false;
                    self.stat |= 0x08;
                }
            }
            SPI1_CK_SE => self.ck_se = val,
            _ => return false,
        }
        true
    }
}
