use crate::sfr::*;

#[derive(Debug, Clone)]
pub struct Adc {
    pub dma_addr: u16,
    pub dma_cn: u8,
    pub ck_se: u8,
    pub stat: u8,
    pub ctrl: u8,
    pub chann: u8,
    pub setup: u8,
    pub ex_sw: u8,

    /// Simulated analog inputs for AIN0..AIN7 (11-bit raw 0..=2047)
    pub channels_raw: [u16; 8],
    pub fifo: Vec<u16>,
    pub last_result: u16,

    prev_sample_bit: bool,
    cycle_acc: u32,
    auto_channel_toggle: bool,
}

impl Default for Adc {
    fn default() -> Self {
        Self::new()
    }
}

impl Adc {
    pub fn new() -> Self {
        Self {
            dma_addr: 0,
            dma_cn: 0,
            ck_se: 0,
            stat: 0,
            ctrl: 0,
            chann: 0,
            setup: 0,
            ex_sw: 0,
            channels_raw: [0; 8],
            fifo: Vec::new(),
            last_result: 0,
            prev_sample_bit: false,
            cycle_acc: 0,
            auto_channel_toggle: false,
        }
    }

    pub fn reset(&mut self) {
        let ch = self.channels_raw;
        *self = Self::new();
        self.channels_raw = ch;
    }

    pub fn set_channel_raw(&mut self, channel: u8, value: u16) {
        if (channel as usize) < 8 {
            self.channels_raw[channel as usize] = value.min(2047);
        }
    }

    pub fn set_channel_mv(&mut self, channel: u8, mv: u16) {
        let raw = ((mv.min(3300) as u32) * 2047 / 3300) as u16;
        self.set_channel_raw(channel, raw);
    }

    fn current_channel(&self) -> usize {
        let mod_bits = (self.ctrl >> 4) & 0x03;
        match mod_bits {
            0 => {
                // Bitmask in ADC_CHANN: pick lowest set bit, or 0
                let tz = self.chann.trailing_zeros();
                if tz < 8 { tz as usize } else { 0 }
            }
            1 => if self.auto_channel_toggle { 1 } else { 0 },
            2 => if self.auto_channel_toggle { 4 } else { 6 },
            3 => if self.auto_channel_toggle { 7 } else { 6 },
            _ => 0,
        }
    }

    fn finish_conversion(&mut self, xram: &mut [u8; 65536]) {
        let ch = self.current_channel();
        let raw11 = self.channels_raw[ch].min(2047);
        let result = if (self.ex_sw & 0x04) != 0 {
            raw11
        } else {
            raw11 >> 1
        };
        self.last_result = result;
        if self.fifo.len() < 2 {
            self.fifo.push(result);
        } else {
            self.stat |= 0x40; // bADC_IF_FIFO_OV
        }
        self.stat |= 0x10; // bADC_IF_ACT
        if (self.ctrl & 0x30) == 0 {
            self.stat |= 0x04; // bADC_DATA_OK
        } else {
            if self.auto_channel_toggle {
                self.stat |= 0x04;
            } else {
                self.stat &= !0x04;
            }
            self.auto_channel_toggle = !self.auto_channel_toggle;
        }

        if (self.setup & 0x80) != 0 && self.dma_cn > 0 {
            let val = if self.fifo.is_empty() {
                result
            } else {
                self.fifo.remove(0)
            };
            let bytes = val.to_le_bytes();
            xram[self.dma_addr as usize] = bytes[0];
            xram[self.dma_addr.wrapping_add(1) as usize] = bytes[1];
            self.dma_addr = self.dma_addr.wrapping_add(2);
            self.dma_cn -= 1;
            if self.dma_cn == 0 {
                self.stat |= 0x80; // bADC_IF_DMA_END
            }
        }
        self.update_fifo_cnt();
    }

    fn update_fifo_cnt(&mut self) {
        let cnt = (self.fifo.len().min(2) as u8) & 0x03;
        self.stat = (self.stat & !0x03) | cnt;
    }

    pub fn tick(&mut self, cycles: u32, xram: &mut [u8; 65536]) {
        if (self.setup & 0x04) == 0 {
            return; // ADC powered off
        }
        let auto_cycle = self.ctrl & 0x0F;
        if auto_cycle > 0 {
            let div = (self.ck_se & 0x7F).max(1) as u32;
            let period = div * (auto_cycle as u32) * 16;
            self.cycle_acc += cycles;
            while self.cycle_acc >= period {
                self.cycle_acc -= period;
                self.finish_conversion(xram);
            }
        }
    }

    pub fn irq_pending(&self) -> bool {
        let act = (self.setup & 0x10) != 0 && (self.stat & 0x10) != 0;
        let ov = (self.setup & 0x40) != 0 && (self.stat & 0x40) != 0;
        let ain7 = (self.setup & 0x20) != 0 && (self.stat & 0x20) != 0;
        let dma = (self.setup & 0x80) != 0 && (self.stat & 0x80) != 0;
        act || ov || ain7 || dma
    }

    pub fn read_sfr(&mut self, addr: u8) -> Option<u8> {
        Some(match addr {
            ADC_DMA_AL => (self.dma_addr & 0xFF) as u8,
            ADC_DMA_AH => (self.dma_addr >> 8) as u8,
            ADC_DMA_CN => self.dma_cn,
            ADC_CK_SE => self.ck_se,
            ADC_STAT => self.stat,
            ADC_CTRL => self.ctrl,
            ADC_CHANN => self.chann,
            ADC_FIFO_L => {
                let v = self.fifo.first().copied().unwrap_or(self.last_result);
                (v & 0xFF) as u8
            }
            ADC_FIFO_H => {
                let v = if !self.fifo.is_empty() {
                    let item = self.fifo.remove(0);
                    self.update_fifo_cnt();
                    item
                } else {
                    self.last_result
                };
                (v >> 8) as u8
            }
            ADC_SETUP => self.setup,
            ADC_EX_SW => self.ex_sw,
            _ => return None,
        })
    }

    pub fn write_sfr(&mut self, addr: u8, val: u8, xram: &mut [u8; 65536]) -> bool {
        match addr {
            ADC_DMA_AL => self.dma_addr = (self.dma_addr & 0xFF00) | (val as u16),
            ADC_DMA_AH => self.dma_addr = (self.dma_addr & 0x00FF) | ((val as u16) << 8),
            ADC_DMA_CN => {
                self.dma_cn = val;
                self.stat &= !0x80;
            }
            ADC_CK_SE => self.ck_se = val,
            ADC_STAT => {
                self.stat &= !(val & 0xF0);
            }
            ADC_CTRL => {
                let new_sample = (val & 0x80) != 0;
                if self.prev_sample_bit && !new_sample && (self.setup & 0x04) != 0 && (val & 0x0F) == 0 {
                    // Manual sample pulse falling edge completes conversion
                    self.finish_conversion(xram);
                }
                if new_sample && (self.ctrl & 0x30) == 0 {
                    self.stat &= !0x04; // clear bADC_DATA_OK during sampling
                }
                self.prev_sample_bit = new_sample;
                self.ctrl = val;
            }
            ADC_CHANN => self.chann = val,
            ADC_SETUP => self.setup = val,
            ADC_EX_SW => self.ex_sw = val,
            _ => return false,
        }
        true
    }
}
