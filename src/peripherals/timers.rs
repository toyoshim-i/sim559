use crate::peripherals::gpio::{Gpio, PinEdges};
use crate::sfr::*;

#[derive(Debug, Clone, Default)]
pub struct TimerTickResult {
    pub t0_overflows: u32,
    pub t1_overflows: u32,
    pub t2_baud_ticks: u32,
    pub t2_overflows: u32,
    pub t3_overflows: u32,
    pub pwm_cycle_ends: u32,
}

#[derive(Debug, Clone)]
pub struct Timers {
    // Timer 0 / 1
    pub tcon: u8,
    pub tmod: u8,
    pub tl0: u8,
    pub th0: u8,
    pub tl1: u8,
    pub th1: u8,
    t0_prescale_acc: u32,
    t1_prescale_acc: u32,

    // Timer 2
    pub t2con: u8,
    pub t2mod: u8,
    pub rcap2l: u8,
    pub rcap2h: u8,
    pub tl2: u8,
    pub th2: u8,
    t2_prescale_acc: u32,
    pub t2_out_state: bool,

    // Timer 3
    pub t3_setup: u8,
    pub t3_ck_se: u16,
    pub t3_count: u16,
    pub t3_end: u16,
    pub t3_stat: u8,
    pub t3_ctrl: u8,
    pub t3_dma_cn: u8,
    pub t3_dma_addr: u16,
    pub t3_fifo: Vec<u16>,
    t3_active_duty: Option<u16>,
    t3_prescale_acc: u32,
    pub t3_pwm_state: bool,

    // PWM1 / PWM2
    pub pwm_data: u8,
    pub pwm_data2: u8,
    pub pwm_ctrl: u8,
    pub pwm_ck_se: u8,
    pub pwm_cycle: u8,
    pwm_prescale_acc: u32,
    pwm_cnt: u8,
    pub pwm1_out_state: bool,
    pub pwm2_out_state: bool,
}

impl Default for Timers {
    fn default() -> Self {
        Self::new()
    }
}

impl Timers {
    pub fn new() -> Self {
        Self {
            tcon: 0,
            tmod: 0,
            tl0: 0,
            th0: 0,
            tl1: 0,
            th1: 0,
            t0_prescale_acc: 0,
            t1_prescale_acc: 0,
            t2con: 0,
            t2mod: 0,
            rcap2l: 0,
            rcap2h: 0,
            tl2: 0,
            th2: 0,
            t2_prescale_acc: 0,
            t2_out_state: false,
            t3_setup: 0,
            t3_ck_se: 0x0020,
            t3_count: 0,
            t3_end: 0xFFFF,
            t3_stat: 0,
            t3_ctrl: 0,
            t3_dma_cn: 0,
            t3_dma_addr: 0,
            t3_fifo: Vec::new(),
            t3_active_duty: None,
            t3_prescale_acc: 0,
            t3_pwm_state: false,
            pwm_data: 0,
            pwm_data2: 0,
            pwm_ctrl: 0,
            pwm_ck_se: 0,
            pwm_cycle: 0,
            pwm_prescale_acc: 0,
            pwm_cnt: 0,
            pwm1_out_state: false,
            pwm2_out_state: false,
        }
    }

    pub fn reset(&mut self) {
        *self = Self::new();
    }

    fn t0_div(&self) -> u32 {
        if (self.t2mod & 0x10) != 0 {
            if (self.t2mod & 0x80) != 0 { 1 } else { 4 }
        } else {
            12
        }
    }

    fn t1_div(&self) -> u32 {
        if (self.t2mod & 0x20) != 0 {
            if (self.t2mod & 0x80) != 0 { 1 } else { 4 }
        } else {
            12
        }
    }

    fn t2_div(&self) -> u32 {
        let baud_mode = (self.t2con & 0x30) != 0;
        if (self.t2mod & 0x40) != 0 {
            if (self.t2mod & 0x80) != 0 { 1 } else { 2 }
        } else if baud_mode {
            4
        } else {
            12
        }
    }

    fn step_t0_tick(&mut self) -> bool {
        let mode = self.tmod & 0x03;
        let mut ovf = false;
        match mode {
            0 => {
                // 13-bit timer: TH0 (8b) + TL0[4:0] (5b)
                let lo = (self.tl0 & 0x1F).wrapping_add(1);
                if lo >= 32 {
                    self.tl0 &= 0xE0;
                    let (hi, c) = self.th0.overflowing_add(1);
                    self.th0 = hi;
                    if c {
                        ovf = true;
                    }
                } else {
                    self.tl0 = (self.tl0 & 0xE0) | lo;
                }
            }
            1 => {
                // 16-bit timer
                let (lo, c1) = self.tl0.overflowing_add(1);
                self.tl0 = lo;
                if c1 {
                    let (hi, c2) = self.th0.overflowing_add(1);
                    self.th0 = hi;
                    if c2 {
                        ovf = true;
                    }
                }
            }
            2 => {
                // 8-bit auto-reload
                let (lo, c) = self.tl0.overflowing_add(1);
                if c {
                    self.tl0 = self.th0;
                    ovf = true;
                } else {
                    self.tl0 = lo;
                }
            }
            3 => {
                // Split 8-bit timer TL0
                let (lo, c) = self.tl0.overflowing_add(1);
                self.tl0 = lo;
                if c {
                    ovf = true;
                }
            }
            _ => {}
        }
        if ovf {
            self.tcon |= 0x20; // TF0
        }
        ovf
    }

    fn step_t1_tick(&mut self) -> bool {
        let mode = (self.tmod >> 4) & 0x03;
        let mut ovf = false;
        match mode {
            0 => {
                let lo = (self.tl1 & 0x1F).wrapping_add(1);
                if lo >= 32 {
                    self.tl1 &= 0xE0;
                    let (hi, c) = self.th1.overflowing_add(1);
                    self.th1 = hi;
                    if c {
                        ovf = true;
                    }
                } else {
                    self.tl1 = (self.tl1 & 0xE0) | lo;
                }
            }
            1 => {
                let (lo, c1) = self.tl1.overflowing_add(1);
                self.tl1 = lo;
                if c1 {
                    let (hi, c2) = self.th1.overflowing_add(1);
                    self.th1 = hi;
                    if c2 {
                        ovf = true;
                    }
                }
            }
            2 => {
                let (lo, c) = self.tl1.overflowing_add(1);
                if c {
                    self.tl1 = self.th1;
                    ovf = true;
                } else {
                    self.tl1 = lo;
                }
            }
            3 => {}
            _ => {}
        }
        if ovf {
            self.tcon |= 0x80; // TF1
        }
        ovf
    }

    pub fn tick(
        &mut self,
        cycles: u32,
        gpio: &mut Gpio,
        xram: &mut [u8; 65536],
        edges: PinEdges,
    ) -> TimerTickResult {
        let mut res = TimerTickResult::default();

        // Timer 0
        let t0_gate_ok = (self.tmod & 0x08) == 0 || gpio.resolve_pin(3, 2).to_bool();
        if (self.tcon & 0x10) != 0 && t0_gate_ok {
            if (self.tmod & 0x04) != 0 {
                if edges.t0_falling && self.step_t0_tick() {
                    res.t0_overflows += 1;
                }
            } else {
                let div = self.t0_div();
                self.t0_prescale_acc += cycles;
                while self.t0_prescale_acc >= div {
                    self.t0_prescale_acc -= div;
                    if self.step_t0_tick() {
                        res.t0_overflows += 1;
                    }
                }
            }
        }

        // Timer 1 (or TH0 in Timer0 mode 3)
        if (self.tmod & 0x03) == 3 {
            if (self.tcon & 0x40) != 0 {
                let div = self.t0_div();
                self.t1_prescale_acc += cycles;
                while self.t1_prescale_acc >= div {
                    self.t1_prescale_acc -= div;
                    let (hi, c) = self.th0.overflowing_add(1);
                    self.th0 = hi;
                    if c {
                        self.tcon |= 0x80;
                        res.t1_overflows += 1;
                    }
                }
            }
        } else {
            let t1_gate_ok = (self.tmod & 0x80) == 0 || gpio.resolve_pin(3, 3).to_bool();
            if (self.tcon & 0x40) != 0 && t1_gate_ok {
                if (self.tmod & 0x40) != 0 {
                    if edges.t1_falling && self.step_t1_tick() {
                        res.t1_overflows += 1;
                    }
                } else {
                    let div = self.t1_div();
                    self.t1_prescale_acc += cycles;
                    while self.t1_prescale_acc >= div {
                        self.t1_prescale_acc -= div;
                        if self.step_t1_tick() {
                            res.t1_overflows += 1;
                        }
                    }
                }
            }
        }

        // Timer 2
        if (self.t2con & 0x04) != 0 {
            let div = self.t2_div();
            self.t2_prescale_acc += cycles;
            while self.t2_prescale_acc >= div {
                self.t2_prescale_acc -= div;
                let mut cnt = u16::from_le_bytes([self.tl2, self.th2]);
                let (next, ovf) = cnt.overflowing_add(1);
                if ovf {
                    if (self.t2con & 0x30) != 0 {
                        // Baud rate generator mode
                        res.t2_baud_ticks += 1;
                        cnt = u16::from_le_bytes([self.rcap2l, self.rcap2h]);
                    } else if (self.t2con & 0x01) == 0 {
                        // 16-bit auto-reload
                        cnt = u16::from_le_bytes([self.rcap2l, self.rcap2h]);
                        self.t2con |= 0x80; // TF2
                        self.t2_out_state = !self.t2_out_state;
                        res.t2_overflows += 1;
                    } else {
                        cnt = 0;
                        self.t2con |= 0x80;
                        res.t2_overflows += 1;
                    }
                } else {
                    cnt = next;
                }
                let bytes = cnt.to_le_bytes();
                self.tl2 = bytes[0];
                self.th2 = bytes[1];
            }

            if (self.t2mod & 0x02) != 0 {
                gpio.set_alt_out(1, 0, Some(self.t2_out_state));
            }
            // Capture 1 / 2
            let cap_mode = (self.t2mod >> 2) & 0x03;
            let cap_trig = |e: (bool, bool)| match cap_mode {
                1 => e.0 || e.1,
                2 => e.1,
                3 => e.0,
                _ => false,
            };
            if (self.t2con & 0x09) == 0x09 && cap_trig(edges.cap2) {
                self.rcap2l = self.tl2;
                self.rcap2h = self.th2;
                self.t2con |= 0x40; // EXF2
            }
            if (self.t2mod & 0x01) != 0 && cap_trig(edges.cap1) {
                self.t2con |= 0x40;
            }
        }

        // Timer 3
        if (self.t3_ctrl & 0x04) != 0 {
            let div = (self.t3_ck_se & 0x0FFF).max(1) as u32;
            let is_capture = (self.t3_ctrl & 0x01) != 0;
            self.t3_prescale_acc += cycles;
            while self.t3_prescale_acc >= div {
                self.t3_prescale_acc -= div;
                if !is_capture {
                    // Timer / PWM mode
                    self.t3_count = self.t3_count.wrapping_add(1);
                    if self.t3_count >= self.t3_end {
                        self.t3_count = 0;
                        self.t3_stat |= 0x10; // bT3_IF_END
                        res.t3_overflows += 1;
                        if !self.t3_fifo.is_empty() {
                            self.t3_active_duty = Some(self.t3_fifo.remove(0));
                        }
                        if (self.t3_ctrl & 0x10) != 0 && self.t3_dma_cn > 0 {
                            let lo = xram[self.t3_dma_addr as usize];
                            let hi = xram[self.t3_dma_addr.wrapping_add(1) as usize];
                            let word = u16::from_le_bytes([lo, hi]);
                            if self.t3_fifo.len() < 8 {
                                self.t3_fifo.push(word);
                            }
                            self.t3_dma_addr = self.t3_dma_addr.wrapping_add(2);
                            self.t3_dma_cn -= 1;
                            if self.t3_dma_cn == 0 {
                                self.t3_stat |= 0x80; // bT3_IF_DMA_END
                            }
                        }
                        if self.t3_fifo.len() <= 3 {
                            self.t3_stat |= 0x20; // bT3_IF_FIFO_REQ
                        }
                    }
                    let duty = self
                        .t3_active_duty
                        .or_else(|| self.t3_fifo.first().copied())
                        .unwrap_or(self.t3_end / 2);
                    let active = self.t3_count < duty;
                    let polar = (self.t3_ctrl & 0x20) != 0;
                    self.t3_pwm_state = if polar { !active } else { active };
                } else {
                    // Capture mode: advance counter
                    self.t3_count = self.t3_count.wrapping_add(1);
                    if self.t3_count >= self.t3_end {
                        self.t3_count = 0;
                        self.t3_stat |= 0x10;
                        res.t3_overflows += 1;
                    }
                }
            }

            // Capture edge check runs once per simulator tick outside the prescaler loop
            if is_capture {
                let cap_mode = (self.t3_ctrl >> 6) & 0x03;
                let triggered = match cap_mode {
                    1 => edges.cap3.0 || edges.cap3.1,
                    2 => edges.cap3.1,
                    3 => edges.cap3.0,
                    _ => false,
                };
                if triggered {
                    if self.t3_fifo.len() < 8 {
                        self.t3_fifo.push(self.t3_count);
                    } else {
                        self.t3_stat |= 0x40; // bT3_IF_FIFO_OV
                    }
                    if self.t3_fifo.len() >= 4 {
                        self.t3_stat |= 0x20; // bT3_IF_FIFO_REQ
                    }
                    if (self.t3_ctrl & 0x10) != 0 && self.t3_dma_cn > 0 && !self.t3_fifo.is_empty() {
                        let val = self.t3_fifo.remove(0).to_le_bytes();
                        xram[self.t3_dma_addr as usize] = val[0];
                        xram[self.t3_dma_addr.wrapping_add(1) as usize] = val[1];
                        self.t3_dma_addr = self.t3_dma_addr.wrapping_add(2);
                        self.t3_dma_cn -= 1;
                        if self.t3_dma_cn == 0 {
                            self.t3_stat |= 0x80;
                        }
                    }
                    self.t3_count = 0;
                    self.t3_stat |= 0x10;
                }
            }

            if (self.t3_ctrl & 0x09) == 0x08 {
                let (port, pin) = if (gpio.pin_func & B_TMR3_PIN_X) != 0 {
                    (4, 2)
                } else {
                    (1, 2)
                };
                gpio.set_alt_out(port, pin, Some(self.t3_pwm_state));
            }
        }

        // PWM1 / PWM2
        let pwm1_en = (self.pwm_ctrl & 0x08) != 0;
        let pwm2_en = (self.pwm_ctrl & 0x04) != 0 && (self.pwm_ctrl & 0x01) == 0;
        if pwm1_en || pwm2_en {
            let div = if self.pwm_ck_se == 0 { 256 } else { self.pwm_ck_se as u32 };
            let period = if self.pwm_cycle == 0 { 256u16 } else { self.pwm_cycle as u16 };
            self.pwm_prescale_acc += cycles;
            while self.pwm_prescale_acc >= div {
                self.pwm_prescale_acc -= div;
                let next = (self.pwm_cnt as u16) + 1;
                if next >= period {
                    self.pwm_cnt = 0;
                    self.pwm_ctrl |= 0x10; // bPWM_IF_END
                    res.pwm_cycle_ends += 1;
                } else {
                    self.pwm_cnt = next as u8;
                }
                let p1_act = self.pwm_cnt < self.pwm_data;
                let p1_pol = (self.pwm_ctrl & 0x20) != 0;
                self.pwm1_out_state = if p1_pol { !p1_act } else { p1_act };

                let p2_act = self.pwm_cnt < self.pwm_data2;
                let p2_pol = (self.pwm_ctrl & 0x40) != 0;
                self.pwm2_out_state = if p2_pol { !p2_act } else { p2_act };
            }
            let alt = (gpio.pin_func & B_PWM1_PIN_X) != 0;
            if pwm1_en {
                let (p, b) = if alt { (4, 3) } else { (2, 4) };
                gpio.set_alt_out(p, b, Some(self.pwm1_out_state));
            }
            if pwm2_en {
                let (p, b) = if alt { (4, 5) } else { (2, 5) };
                gpio.set_alt_out(p, b, Some(self.pwm2_out_state));
            }
        }

        res
    }

    pub fn read_sfr(&mut self, addr: u8) -> Option<u8> {
        Some(match addr {
            TCON => self.tcon,
            TMOD => self.tmod,
            TL0 => self.tl0,
            TL1 => self.tl1,
            TH0 => self.th0,
            TH1 => self.th1,
            T2CON => self.t2con,
            T2MOD => self.t2mod,
            RCAP2L => self.rcap2l,
            RCAP2H => self.rcap2h,
            TL2 => self.tl2,
            TH2 => self.th2,
            T3_SETUP => self.t3_setup,
            T3_COUNT_L => {
                if (self.t3_setup & 0x01) != 0 {
                    (self.t3_ck_se & 0xFF) as u8
                } else {
                    (self.t3_count & 0xFF) as u8
                }
            }
            T3_COUNT_H => {
                if (self.t3_setup & 0x01) != 0 {
                    (self.t3_ck_se >> 8) as u8
                } else {
                    (self.t3_count >> 8) as u8
                }
            }
            T3_END_L => (self.t3_end & 0xFF) as u8,
            T3_END_H => (self.t3_end >> 8) as u8,
            T3_STAT => {
                let fifo_cnt = (self.t3_fifo.len().min(8) as u8) & 0x0F;
                (self.t3_stat & 0xF0) | fifo_cnt
            }
            T3_CTRL => self.t3_ctrl,
            T3_DMA_CN => self.t3_dma_cn,
            T3_DMA_AL => (self.t3_dma_addr & 0xFF) as u8,
            T3_DMA_AH => (self.t3_dma_addr >> 8) as u8,
            T3_FIFO_L => self.t3_fifo.first().map(|v| (*v & 0xFF) as u8).unwrap_or(0),
            T3_FIFO_H => {
                if self.t3_fifo.is_empty() {
                    0
                } else {
                    let v = self.t3_fifo.remove(0);
                    (v >> 8) as u8
                }
            }
            PWM_DATA2 => self.pwm_data2,
            PWM_DATA => self.pwm_data,
            PWM_CTRL => self.pwm_ctrl,
            PWM_CK_SE => self.pwm_ck_se,
            PWM_CYCLE => self.pwm_cycle,
            _ => return None,
        })
    }

    pub fn write_sfr(&mut self, addr: u8, val: u8) -> bool {
        match addr {
            TCON => self.tcon = val,
            TMOD => self.tmod = val,
            TL0 => self.tl0 = val,
            TL1 => self.tl1 = val,
            TH0 => self.th0 = val,
            TH1 => self.th1 = val,
            T2CON => self.t2con = val,
            T2MOD => self.t2mod = val,
            RCAP2L => self.rcap2l = val,
            RCAP2H => self.rcap2h = val,
            TL2 => self.tl2 = val,
            TH2 => self.th2 = val,
            T3_SETUP => self.t3_setup = val,
            T3_CK_SE_L => {
                if (self.t3_setup & 0x01) != 0 {
                    self.t3_ck_se = (self.t3_ck_se & 0x0F00) | (val as u16);
                }
            }
            T3_CK_SE_H => {
                if (self.t3_setup & 0x01) != 0 {
                    self.t3_ck_se = (self.t3_ck_se & 0x00FF) | (((val & 0x0F) as u16) << 8);
                }
            }
            T3_END_L => self.t3_end = (self.t3_end & 0xFF00) | (val as u16),
            T3_END_H => self.t3_end = (self.t3_end & 0x00FF) | ((val as u16) << 8),
            T3_STAT => {
                // Write 1 to clear bits [7:4]
                self.t3_stat &= !(val & 0xF0);
            }
            T3_CTRL => {
                self.t3_ctrl = val;
                if (val & 0x02) != 0 {
                    // bT3_CLR_ALL
                    self.t3_count = 0;
                    self.t3_fifo.clear();
                    self.t3_active_duty = None;
                }
            }
            T3_DMA_CN => {
                self.t3_dma_cn = val;
                self.t3_stat &= !0x80;
            }
            T3_DMA_AL => self.t3_dma_addr = (self.t3_dma_addr & 0xFF00) | (val as u16),
            T3_DMA_AH => self.t3_dma_addr = (self.t3_dma_addr & 0x00FF) | ((val as u16) << 8),
            T3_FIFO_L => {
                if self.t3_fifo.len() < 8 {
                    self.t3_fifo.push(val as u16);
                }
            }
            T3_FIFO_H => {
                if let Some(last) = self.t3_fifo.last_mut() {
                    *last = (*last & 0x00FF) | ((val as u16) << 8);
                }
            }
            PWM_DATA2 => self.pwm_data2 = val,
            PWM_DATA => {
                self.pwm_data = val;
                self.pwm_ctrl &= !0x10;
            }
            PWM_CTRL => {
                let clear_mask = val & 0x10;
                self.pwm_ctrl = (val & !0x10) | (self.pwm_ctrl & !clear_mask & 0x10);
                if (val & 0x02) != 0 {
                    self.pwm_cnt = 0;
                }
            }
            PWM_CK_SE => self.pwm_ck_se = val,
            PWM_CYCLE => {
                self.pwm_cycle = val;
                self.pwm_ctrl &= !0x10;
            }
            _ => return false,
        }
        true
    }
}
