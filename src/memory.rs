use crate::loader::FirmwareImage;
use crate::sfr::{B_CODE_WE, B_DATA_WE, ROM_CMD_ERASE, ROM_CMD_PROG};

/// Memory and Flash-ROM controller for CH559.
#[derive(Clone)]
pub struct Memory {
    /// 64 KB Flash-ROM (Code Flash 0x0000..=0xEFFF, Data Flash 0xF000..=0xF3FF, Bootloader 0xF400..=0xFFFF)
    pub code: [u8; 65536],
    /// 256 bytes Internal RAM
    pub iram: [u8; 256],
    /// 64 KB XDATA address space (0x0000..=0x17FF on-chip xRAM, 0x4000..=0xFFFF xBUS)
    pub xram: [u8; 65536],
    /// LED controller xSFR backing store (0x2880..=0x288F)
    pub led_xsfr: [u8; 16],

    // Flash programming registers
    pub rom_addr_l: u8,
    pub rom_addr_h: u8,
    pub rom_data_l: u8,
    pub rom_data_h: u8,
    pub rom_status: u8,
}

impl Default for Memory {
    fn default() -> Self {
        Self::new()
    }
}

impl Memory {
    pub fn new() -> Self {
        Self {
            code: [0xFF; 65536],
            iram: [0; 256],
            xram: [0; 65536],
            led_xsfr: [0; 16],
            rom_addr_l: 0,
            rom_addr_h: 0,
            rom_data_l: 0,
            rom_data_h: 0,
            rom_status: 0x40, // bROM_ADDR_OK default idle
        }
    }

    pub fn reset_ram(&mut self) {
        self.iram = [0; 256];
        self.xram = [0; 65536];
        self.led_xsfr = [0; 16];
        self.rom_addr_l = 0;
        self.rom_addr_h = 0;
        self.rom_data_l = 0;
        self.rom_data_h = 0;
        self.rom_status = 0x40;
    }

    pub fn clear_code(&mut self) {
        self.code = [0xFF; 65536];
    }

    pub fn load_firmware(&mut self, img: &FirmwareImage) {
        for (addr, data) in &img.segments {
            for (i, &b) in data.iter().enumerate() {
                let target = addr.wrapping_add(i as u16) as usize;
                self.code[target] = b;
            }
        }
    }

    #[inline]
    pub fn read_code(&self, addr: u16) -> u8 {
        self.code[addr as usize]
    }

    #[inline]
    pub fn write_code(&mut self, addr: u16, val: u8) {
        self.code[addr as usize] = val;
    }

    #[inline]
    pub fn read_iram(&self, addr: u8) -> u8 {
        self.iram[addr as usize]
    }

    #[inline]
    pub fn write_iram(&mut self, addr: u8, val: u8) {
        self.iram[addr as usize] = val;
    }

    fn flash_addr_writable(addr: u16, global_cfg: u8) -> bool {
        if addr < 0xF000 {
            (global_cfg & B_CODE_WE) != 0
        } else if addr < 0xF400 {
            (global_cfg & B_DATA_WE) != 0
        } else {
            // Bootloader area 0xF400..=0xFFFF is protected
            false
        }
    }

    pub fn execute_rom_cmd(&mut self, cmd: u8, global_cfg: u8) {
        let addr = u16::from_le_bytes([self.rom_addr_l, self.rom_addr_h]);
        match cmd {
            ROM_CMD_ERASE => {
                if Self::flash_addr_writable(addr, global_cfg) {
                    let sector_base = (addr & 0xFC00) as usize;
                    for i in 0..1024 {
                        self.code[sector_base + i] = 0xFF;
                    }
                    // CH559 datasheet & chlib expect 0xC0 (0x80 | bROM_ADDR_OK) on success.
                    self.rom_status = 0xC0;
                } else {
                    self.rom_status = 0x00;
                }
            }
            ROM_CMD_PROG => {
                let even_addr = addr & !1;
                if Self::flash_addr_writable(even_addr, global_cfg) {
                    let idx = even_addr as usize;
                    // Flash programming clears bits from 1 -> 0.
                    self.code[idx] &= self.rom_data_l;
                    self.code[idx + 1] &= self.rom_data_h;
                    self.rom_status = 0xC0;
                } else {
                    self.rom_status = 0x00;
                }
            }
            _ => {
                self.rom_status = 0x02; // bROM_CMD_ERR
            }
        }
    }
}
