use crate::peripherals::gpio::Gpio;
use crate::sfr::*;
use serde::Serialize;
use std::collections::VecDeque;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum UsbToken {
    Out = 0x00,
    Sof = 0x10,
    In = 0x20,
    Setup = 0x30,
}

impl UsbToken {
    pub fn from_str_opt(s: &str) -> Option<Self> {
        match s.to_ascii_lowercase().as_str() {
            "out" => Some(Self::Out),
            "sof" => Some(Self::Sof),
            "in" => Some(Self::In),
            "setup" => Some(Self::Setup),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct UsbLogEntry {
    pub cycle: u64,
    pub mode: String,
    pub event: String,
    pub ep: u8,
    pub handshake: String,
    pub data_hex: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct UsbDeviceTransferOutcome {
    pub handshake: String,
    pub ep: u8,
    pub token: String,
    pub rx_len: u8,
    pub tx_data: Vec<u8>,
}

#[derive(Debug, Clone)]
pub struct HostQueuedResponse {
    pub handshake_pid: u8, // e.g. 0x02 = ACK, 0x0A = NAK, 0x0E = STALL, 0x00 = TIMEOUT
    pub data: Vec<u8>,
}

#[derive(Debug, Clone)]
pub struct Usb {
    pub rx_len: u8,
    pub ep_ctrl: [u8; 5],  // EP0..EP4
    pub ep_t_len: [u8; 5], // EP0..EP4
    pub int_fg: u8,
    pub int_st: u8,
    pub mis_st: u8,
    pub hub_st: u8,
    pub int_en: u8,
    pub ctrl: u8,
    pub dev_ad: u8,
    pub udev_ctrl: u8,
    pub uhub1_ctrl: u8,
    pub dma_addr: u16,

    // xSFRs (0x2446..=0x244F)
    pub uep4_1_mod: u8,
    pub uep2_3_mod: u8,
    pub ep_dma: [u16; 4], // EP0..EP3 big-endian DMA base addresses

    // Host mode transaction state
    pub uh_ep_pid: u8,
    host_pending_cycles: u32,
    sof_cycle_acc: u32,
    pub host_response_queue: VecDeque<HostQueuedResponse>,
    pub event_log: Vec<UsbLogEntry>,
}

impl Default for Usb {
    fn default() -> Self {
        Self::new()
    }
}

impl Usb {
    pub fn new() -> Self {
        Self {
            rx_len: 0,
            ep_ctrl: [0; 5],
            ep_t_len: [0; 5],
            int_fg: 0,
            int_st: 0,
            mis_st: 0x20, // bUMS_SIE_FREE
            hub_st: 0,
            int_en: 0,
            ctrl: 0,
            dev_ad: 0,
            udev_ctrl: 0,
            uhub1_ctrl: 0,
            dma_addr: 0,
            uep4_1_mod: 0,
            uep2_3_mod: 0,
            ep_dma: [0; 4],
            uh_ep_pid: 0,
            host_pending_cycles: 0,
            sof_cycle_acc: 0,
            host_response_queue: VecDeque::new(),
            event_log: Vec::new(),
        }
    }

    pub fn reset(&mut self) {
        *self = Self::new();
    }

    pub fn is_host_mode(&self) -> bool {
        (self.ctrl & 0x80) != 0
    }

    pub fn irq_pending(&self) -> bool {
        // UIF_BUS_RST / UIF_DETECT (0x01), UIF_TRANSFER (0x02), UIF_SUSPEND (0x04),
        // UIF_HST_SOF (0x08), UIF_FIFO_OV (0x10)
        (self.int_fg & self.int_en & 0x1F) != 0
    }

    fn push_log(&mut self, cycle: u64, mode: &str, event: &str, ep: u8, handshake: &str, data: &[u8]) {
        let data_hex = data.iter().map(|b| format!("{b:02X}")).collect::<Vec<_>>().join(" ");
        self.event_log.push(UsbLogEntry {
            cycle,
            mode: mode.to_string(),
            event: event.to_string(),
            ep,
            handshake: handshake.to_string(),
            data_hex,
        });
        if self.event_log.len() > 256 {
            self.event_log.remove(0);
        }
    }

    pub fn trigger_bus_reset(&mut self, cycle: u64) {
        self.int_fg |= 0x01; // UIF_BUS_RST
        self.mis_st |= 0x08; // bUMS_BUS_RESET
        self.dev_ad = 0;
        self.push_log(cycle, "device", "bus_reset", 0, "RST", &[]);
    }

    pub fn trigger_suspend(&mut self, cycle: u64, suspended: bool) {
        if suspended {
            self.mis_st |= 0x04;
        } else {
            self.mis_st &= !0x04;
        }
        self.int_fg |= 0x04; // UIF_SUSPEND
        self.push_log(
            cycle,
            "device",
            if suspended { "suspend" } else { "resume" },
            0,
            "OK",
            &[],
        );
    }

    fn device_rx_dma_addr(&self, ep: u8) -> u16 {
        match ep {
            0 => self.ep_dma[0],
            4 => self.ep_dma[0].wrapping_add(64),
            1 => {
                let dual = (self.uep4_1_mod & 0x10) != 0;
                let tog = (self.ep_ctrl[1] & 0x80) != 0;
                if dual && tog {
                    self.ep_dma[1].wrapping_add(64)
                } else {
                    self.ep_dma[1]
                }
            }
            2 => {
                let dual = (self.uep2_3_mod & 0x01) != 0;
                let tog = (self.ep_ctrl[2] & 0x80) != 0;
                if dual && tog {
                    self.ep_dma[2].wrapping_add(64)
                } else {
                    self.ep_dma[2]
                }
            }
            3 => {
                let dual = (self.uep2_3_mod & 0x10) != 0;
                let tog = (self.ep_ctrl[3] & 0x80) != 0;
                if dual && tog {
                    self.ep_dma[3].wrapping_add(64)
                } else {
                    self.ep_dma[3]
                }
            }
            _ => 0,
        }
    }

    fn device_tx_dma_addr(&self, ep: u8) -> u16 {
        match ep {
            0 => self.ep_dma[0],
            4 => {
                let rx_en = (self.uep4_1_mod & 0x08) != 0;
                self.ep_dma[0].wrapping_add(if rx_en { 128 } else { 64 })
            }
            1 => {
                let rx_en = (self.uep4_1_mod & 0x80) != 0;
                let dual = (self.uep4_1_mod & 0x10) != 0;
                let mut offset = if rx_en { if dual { 128 } else { 64 } } else { 0 };
                if dual && (self.ep_ctrl[1] & 0x40) != 0 {
                    offset += 64;
                }
                self.ep_dma[1].wrapping_add(offset)
            }
            2 => {
                let rx_en = (self.uep2_3_mod & 0x08) != 0;
                let dual = (self.uep2_3_mod & 0x01) != 0;
                let mut offset = if rx_en { if dual { 128 } else { 64 } } else { 0 };
                if dual && (self.ep_ctrl[2] & 0x40) != 0 {
                    offset += 64;
                }
                self.ep_dma[2].wrapping_add(offset)
            }
            3 => {
                let rx_en = (self.uep2_3_mod & 0x80) != 0;
                let dual = (self.uep2_3_mod & 0x10) != 0;
                let mut offset = if rx_en { if dual { 128 } else { 64 } } else { 0 };
                if dual && (self.ep_ctrl[3] & 0x40) != 0 {
                    offset += 64;
                }
                self.ep_dma[3].wrapping_add(offset)
            }
            _ => 0,
        }
    }

    fn device_ep_enabled(&self, ep: u8, is_in: bool) -> bool {
        match ep {
            0 => true,
            1 => {
                if is_in {
                    (self.uep4_1_mod & 0x40) != 0
                } else {
                    (self.uep4_1_mod & 0x80) != 0
                }
            }
            2 => {
                if is_in {
                    (self.uep2_3_mod & 0x04) != 0
                } else {
                    (self.uep2_3_mod & 0x08) != 0
                }
            }
            3 => {
                if is_in {
                    (self.uep2_3_mod & 0x40) != 0
                } else {
                    (self.uep2_3_mod & 0x80) != 0
                }
            }
            4 => {
                if is_in {
                    (self.uep4_1_mod & 0x04) != 0
                } else {
                    (self.uep4_1_mod & 0x08) != 0
                }
            }
            _ => false,
        }
    }

    pub fn device_transfer(
        &mut self,
        cycle: u64,
        token: UsbToken,
        ep: u8,
        host_data: &[u8],
        xram: &mut [u8; 65536],
    ) -> UsbDeviceTransferOutcome {
        let ep_idx = (ep as usize).min(4);
        let tok_name = match token {
            UsbToken::Out => "OUT",
            UsbToken::Sof => "SOF",
            UsbToken::In => "IN",
            UsbToken::Setup => "SETUP",
        };
        if (self.ctrl & 0x08) != 0 && (self.int_fg & 0x02) != 0 && token != UsbToken::Sof {
            self.int_fg |= 0x80; // U_IS_NAK
            self.int_st |= 0x80; // bUIS_IS_NAK
            let log_bytes = if token == UsbToken::In { &[][..] } else { host_data };
            self.push_log(cycle, "device", tok_name, ep, "NAK", log_bytes);
            return UsbDeviceTransferOutcome {
                handshake: "NAK".to_string(),
                ep,
                token: tok_name.to_string(),
                rx_len: 0,
                tx_data: Vec::new(),
            };
        }

        let ctrl = self.ep_ctrl[ep_idx];
        let mut tx_data = Vec::new();
        let mut rx_len = 0u8;

        let handshake = if token != UsbToken::Sof
            && !self.device_ep_enabled(ep_idx as u8, token == UsbToken::In)
        {
            "TIMEOUT"
        } else {
            match token {
                UsbToken::Setup | UsbToken::Out => {
                    let r_res = ctrl & 0x0C;
                    if token == UsbToken::Out && r_res == 0x08 {
                        self.int_fg |= 0x80;
                        self.int_st |= 0x80;
                        "NAK"
                    } else if token == UsbToken::Out && r_res == 0x0C {
                        "STALL"
                    } else if token == UsbToken::Out && r_res == 0x04 {
                        "TIMEOUT"
                    } else {
                        let dma = self.device_rx_dma_addr(ep_idx as u8);
                        let len = host_data.len().min(64);
                        for (i, &b) in host_data[..len].iter().enumerate() {
                            xram[dma.wrapping_add(i as u16) as usize] = b;
                        }
                        self.dma_addr = dma.wrapping_add(len as u16);
                        self.rx_len = len as u8;
                        rx_len = len as u8;
                        self.int_st = (token as u8) | (ep & 0x0F) | 0x40; // bUIS_TOG_OK
                        self.int_fg = (self.int_fg & !0x80) | 0x02 | 0x40; // UIF_TRANSFER | U_TOG_OK
                        if (ctrl & 0x10) != 0 {
                            self.ep_ctrl[ep_idx] ^= 0x80; // bUEP_AUTO_TOG
                        }
                        "ACK"
                    }
                }
                UsbToken::In => {
                    let t_res = ctrl & 0x03;
                    match t_res {
                        0x00 => {
                            let dma = self.device_tx_dma_addr(ep_idx as u8);
                            let len = (self.ep_t_len[ep_idx] as usize).min(64);
                            for i in 0..len {
                                tx_data.push(xram[dma.wrapping_add(i as u16) as usize]);
                            }
                            self.dma_addr = dma.wrapping_add(len as u16);
                            self.int_st = (UsbToken::In as u8) | (ep & 0x0F) | 0x40;
                            self.int_fg = (self.int_fg & !0x80) | 0x02 | 0x40;
                            if (ctrl & 0x10) != 0 {
                                self.ep_ctrl[ep_idx] ^= 0x40; // bUEP_T_TOG
                            }
                            "ACK"
                        }
                        0x01 => "TIMEOUT",
                        0x03 => "STALL",
                        _ => {
                            self.int_fg |= 0x80;
                            self.int_st |= 0x80;
                            "NAK"
                        }
                    }
                }
                UsbToken::Sof => {
                    self.int_st = (UsbToken::Sof as u8) | (ep & 0x0F);
                    if (self.int_en & 0x80) != 0 {
                        self.int_fg |= 0x02;
                    }
                    "SOF"
                }
            }
        };

        let log_bytes = if token == UsbToken::In { &tx_data[..] } else { host_data };
        self.push_log(cycle, "device", tok_name, ep, handshake, log_bytes);

        UsbDeviceTransferOutcome {
            handshake: handshake.to_string(),
            ep,
            token: tok_name.to_string(),
            rx_len,
            tx_data,
        }
    }

    pub fn host_set_attach(&mut self, cycle: u64, port: u8, attached: bool, low_speed: bool, gpio: &mut Gpio) {
        if port == 0 {
            if attached {
                self.hub_st |= 0x08; // bUHS_H0_ATTACH
                self.mis_st |= 0x01;
                if low_speed {
                    self.hub_st = (self.hub_st | 0x04 | 0x01) & !0x02;
                    gpio.usb_dm_in = true;
                    gpio.usb_dp_in = false;
                } else {
                    self.hub_st = (self.hub_st & !(0x04 | 0x01)) | 0x02;
                    gpio.usb_dp_in = true;
                    gpio.usb_dm_in = false;
                }
            } else {
                self.hub_st &= !0x0F;
                self.mis_st &= !0x01;
                self.udev_ctrl &= !0x01;
                gpio.usb_dp_in = false;
                gpio.usb_dm_in = false;
            }
        } else if attached {
            self.hub_st |= 0x80; // bUHS_H1_ATTACH
            self.mis_st |= 0x02;
            if low_speed {
                self.hub_st = (self.hub_st | 0x40 | 0x10) & !0x20;
                gpio.usb_hm_in = true;
                gpio.usb_hp_in = false;
            } else {
                self.hub_st = (self.hub_st & !(0x40 | 0x10)) | 0x20;
                gpio.usb_hp_in = true;
                gpio.usb_hm_in = false;
            }
        } else {
            self.hub_st &= !0xF0;
            self.mis_st &= !0x02;
            self.uhub1_ctrl &= !0x01;
            gpio.usb_hp_in = false;
            gpio.usb_hm_in = false;
        }
        self.int_fg |= 0x01; // UIF_DETECT
        self.push_log(
            cycle,
            "host",
            if attached { "attach" } else { "detach" },
            port,
            if low_speed { "LS" } else { "FS" },
            &[],
        );
    }

    pub fn queue_host_response(&mut self, handshake_pid: u8, data: Vec<u8>) {
        self.host_response_queue.push_back(HostQueuedResponse {
            handshake_pid: handshake_pid & 0x0F,
            data,
        });
    }

    pub fn tick(&mut self, cycles: u32, fsys_hz: u32, total_cycles: u64, xram: &mut [u8; 65536]) {
        if self.is_host_mode() && (self.ep_ctrl[1] & 0x40) != 0 {
            // UH_SETUP.bUH_SOF_EN (bit 6 of 0xD2) -> 1ms SOF timer
            let sof_cycles = (fsys_hz / 1000).max(100);
            self.sof_cycle_acc += cycles;
            while self.sof_cycle_acc >= sof_cycles {
                self.sof_cycle_acc -= sof_cycles;
                self.int_fg |= 0x08; // UIF_HST_SOF
            }
        }

        if self.host_pending_cycles > 0 {
            if cycles >= self.host_pending_cycles {
                self.host_pending_cycles = 0;
                self.finish_host_transaction(total_cycles, xram);
            } else {
                self.host_pending_cycles -= cycles;
            }
        }
    }

    fn finish_host_transaction(&mut self, cycle: u64, xram: &mut [u8; 65536]) {
        let token_pid = (self.uh_ep_pid >> 4) & 0x0F;
        let ep = self.uh_ep_pid & 0x0F;
        let tx_len = (self.ep_t_len[3] as usize).min(64);
        let mut tx_data = Vec::new();
        if matches!(token_pid, 0x01 | 0x0D) {
            // OUT (0x01) or SETUP (0x0D)
            let dma = self.ep_dma[3];
            for i in 0..tx_len {
                tx_data.push(xram[dma.wrapping_add(i as u16) as usize]);
            }
        }

        let resp = self.host_response_queue.pop_front().unwrap_or_else(|| {
            if matches!(token_pid, 0x01 | 0x0D) {
                HostQueuedResponse {
                    handshake_pid: 0x02, // USB_PID_ACK
                    data: Vec::new(),
                }
            } else {
                HostQueuedResponse {
                    handshake_pid: 0x0A, // USB_PID_NAK
                    data: Vec::new(),
                }
            }
        });

        if token_pid == 0x09 && !resp.data.is_empty() {
            // IN (0x09)
            let dma = self.ep_dma[2];
            let len = resp.data.len().min(64);
            for (i, &b) in resp.data[..len].iter().enumerate() {
                xram[dma.wrapping_add(i as u16) as usize] = b;
            }
            self.rx_len = len as u8;
            self.dma_addr = dma.wrapping_add(len as u16);
        } else {
            self.rx_len = 0;
        }

        let hs = resp.handshake_pid & 0x0F;
        self.int_st = hs | 0x40; // bUIS_TOG_OK
        self.int_fg |= 0x02 | 0x40;
        self.mis_st |= 0x20; // SIE free

        // Auto toggle on ACK
        if hs == 0x02 {
            if token_pid == 0x09 && (self.ep_ctrl[2] & 0x10) != 0 {
                self.ep_ctrl[2] ^= 0x80; // UH_RX_CTRL bUH_R_TOG
            }
            if matches!(token_pid, 0x01 | 0x0D) && (self.ep_ctrl[3] & 0x10) != 0 {
                self.ep_ctrl[3] ^= 0x40; // UH_TX_CTRL bUH_T_TOG
            }
        }

        let hs_str = match hs {
            0x02 => "ACK",
            0x0A => "NAK",
            0x0E => "STALL",
            0x00 => "TIMEOUT",
            _ => "OTHER",
        };
        let tok_str = match token_pid {
            0x01 => "OUT",
            0x09 => "IN",
            0x0D => "SETUP",
            _ => "TOKEN",
        };
        let log_data = if token_pid == 0x09 { &resp.data[..] } else { &tx_data[..] };
        self.push_log(cycle, "host", tok_str, ep, hs_str, log_data);
    }

    pub fn read_sfr(&self, addr: u8) -> Option<u8> {
        Some(match addr {
            USB_RX_LEN => self.rx_len,
            UEP1_CTRL => self.ep_ctrl[1],
            UEP1_T_LEN => self.ep_t_len[1],
            UEP2_CTRL => self.ep_ctrl[2],
            UEP2_T_LEN => if self.is_host_mode() { self.uh_ep_pid } else { self.ep_t_len[2] },
            UEP3_CTRL => self.ep_ctrl[3],
            UEP3_T_LEN => self.ep_t_len[3],
            USB_INT_FG => self.int_fg | (self.mis_st & 0x20),
            USB_INT_ST => self.int_st,
            USB_MIS_ST => self.mis_st,
            USB_HUB_ST => self.hub_st,
            UEP0_CTRL => self.ep_ctrl[0],
            UEP0_T_LEN => self.ep_t_len[0],
            UEP4_CTRL => self.ep_ctrl[4],
            UEP4_T_LEN => self.ep_t_len[4],
            USB_INT_EN => self.int_en,
            USB_CTRL => self.ctrl,
            USB_DEV_AD => self.dev_ad,
            UDEV_CTRL => self.udev_ctrl,
            UHUB1_CTRL => self.uhub1_ctrl,
            USB_DMA_AL => (self.dma_addr & 0xFF) as u8,
            USB_DMA_AH => (self.dma_addr >> 8) as u8,
            _ => return None,
        })
    }

    pub fn write_sfr(&mut self, addr: u8, val: u8) -> bool {
        match addr {
            UEP1_CTRL => self.ep_ctrl[1] = val,
            UEP1_T_LEN => self.ep_t_len[1] = val,
            UEP2_CTRL => self.ep_ctrl[2] = val,
            UEP2_T_LEN => {
                if self.is_host_mode() {
                    self.uh_ep_pid = val;
                    if (val & 0xF0) != 0 {
                        self.host_pending_cycles = 64;
                        self.mis_st &= !0x20;
                    } else {
                        self.host_pending_cycles = 0;
                        self.mis_st |= 0x20;
                    }
                } else {
                    self.ep_t_len[2] = val;
                }
            }
            UEP3_CTRL => self.ep_ctrl[3] = val,
            UEP3_T_LEN => self.ep_t_len[3] = val,
            USB_INT_FG => {
                // Write 1 to clear lower 5 interrupt flags
                let clear = val & 0x1F;
                self.int_fg &= !clear;
                if (clear & 0x01) != 0 {
                    self.mis_st &= !0x08; // clear bUMS_BUS_RESET
                }
            }
            UEP0_CTRL => self.ep_ctrl[0] = val,
            UEP0_T_LEN => self.ep_t_len[0] = val,
            UEP4_CTRL => self.ep_ctrl[4] = val,
            UEP4_T_LEN => self.ep_t_len[4] = val,
            USB_INT_EN => self.int_en = val,
            USB_CTRL => {
                self.ctrl = val;
                if (val & 0x06) != 0 {
                    self.int_fg = 0;
                    self.rx_len = 0;
                    self.host_pending_cycles = 0;
                    self.mis_st |= 0x20;
                }
            }
            USB_DEV_AD => self.dev_ad = val,
            UDEV_CTRL => self.udev_ctrl = val,
            UHUB1_CTRL => self.uhub1_ctrl = val,
            _ => return false,
        }
        true
    }

    pub fn clear_int_fg_bit(&mut self, bit: u8) {
        if bit < 5 {
            self.int_fg &= !(1 << bit);
            if bit == 0 {
                self.mis_st &= !0x08;
            }
        }
    }

    pub fn read_xsfr(&self, addr: u16) -> Option<u8> {
        let off = match addr {
            0x2446..=0x244F => addr - 0x2440,
            0x2546..=0x254F => addr - 0x2540,
            _ => return None,
        };
        Some(match off {
            0x06 => self.uep4_1_mod,
            0x07 => self.uep2_3_mod,
            0x08 => (self.ep_dma[0] >> 8) as u8,
            0x09 => (self.ep_dma[0] & 0xFF) as u8,
            0x0A => (self.ep_dma[1] >> 8) as u8,
            0x0B => (self.ep_dma[1] & 0xFF) as u8,
            0x0C => (self.ep_dma[2] >> 8) as u8,
            0x0D => (self.ep_dma[2] & 0xFF) as u8,
            0x0E => (self.ep_dma[3] >> 8) as u8,
            0x0F => (self.ep_dma[3] & 0xFF) as u8,
            _ => return None,
        })
    }

    pub fn write_xsfr(&mut self, addr: u16, val: u8) -> bool {
        let off = match addr {
            0x2446..=0x244F => addr - 0x2440,
            0x2546..=0x254F => addr - 0x2540,
            _ => return false,
        };
        match off {
            0x06 => self.uep4_1_mod = val,
            0x07 => self.uep2_3_mod = val,
            0x08 => self.ep_dma[0] = (self.ep_dma[0] & 0x00FF) | ((val as u16) << 8),
            0x09 => self.ep_dma[0] = (self.ep_dma[0] & 0xFF00) | (val as u16),
            0x0A => self.ep_dma[1] = (self.ep_dma[1] & 0x00FF) | ((val as u16) << 8),
            0x0B => self.ep_dma[1] = (self.ep_dma[1] & 0xFF00) | (val as u16),
            0x0C => self.ep_dma[2] = (self.ep_dma[2] & 0x00FF) | ((val as u16) << 8),
            0x0D => self.ep_dma[2] = (self.ep_dma[2] & 0xFF00) | (val as u16),
            0x0E => self.ep_dma[3] = (self.ep_dma[3] & 0x00FF) | ((val as u16) << 8),
            0x0F => self.ep_dma[3] = (self.ep_dma[3] & 0xFF00) | (val as u16),
            _ => return false,
        }
        true
    }
}
