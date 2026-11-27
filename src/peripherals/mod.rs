pub mod adc;
pub mod gpio;
pub mod spi;
pub mod timers;
pub mod uart;
pub mod usb;
pub mod wdog;

use crate::cpu::Cpu;
use crate::memory::Memory;
use crate::sfr::*;
use adc::Adc;
use gpio::Gpio;
use spi::{Spi0, Spi1};
use timers::{TimerTickResult, Timers};
use uart::{Uart0, Uart1};
use usb::Usb;
use wdog::Watchdog;

#[derive(Debug, Clone)]
pub struct Peripherals {
    pub gpio: Gpio,
    pub timers: Timers,
    pub uart0: Uart0,
    pub uart1: Uart1,
    pub spi0: Spi0,
    pub spi1: Spi1,
    pub adc: Adc,
    pub wdog: Watchdog,
    pub usb: Usb,
    pub last_tick: TimerTickResult,
}

impl Default for Peripherals {
    fn default() -> Self {
        Self::new()
    }
}

impl Peripherals {
    pub fn new() -> Self {
        Self {
            gpio: Gpio::new(),
            timers: Timers::new(),
            uart0: Uart0::new(),
            uart1: Uart1::new(),
            spi0: Spi0::new(),
            spi1: Spi1::new(),
            adc: Adc::new(),
            wdog: Watchdog::new(),
            usb: Usb::new(),
            last_tick: TimerTickResult::default(),
        }
    }

    pub fn reset(&mut self) {
        self.gpio.reset();
        self.timers.reset();
        self.uart0.reset();
        self.uart1.reset();
        self.spi0.reset();
        self.spi1.reset();
        self.adc.reset();
        self.wdog.reset();
        self.usb.reset();
        self.last_tick = TimerTickResult::default();
    }

    pub fn tick(
        &mut self,
        cycles: u32,
        cpu: &mut Cpu,
        memory: &mut Memory,
    ) {
        let uart1_pin_mod = (self.uart1.ier >> 4) & 0x03;
        let edges = self
            .gpio
            .sample_edges(&mut self.timers.tcon, uart1_pin_mod);
        self.gpio.clear_alt_outputs();

        let tick_res = self
            .timers
            .tick(cycles, &mut self.gpio, &mut memory.xram, edges);
        self.last_tick = tick_res.clone();

        let smod = (cpu.pcon & B_SMOD) != 0;
        let t2_tclk = (self.timers.t2con & 0x10) != 0;
        let t2_rclk = (self.timers.t2con & 0x20) != 0;
        self.uart0.tick(
            cycles,
            smod,
            tick_res.t1_overflows,
            tick_res.t2_baud_ticks,
            t2_tclk,
            t2_rclk,
            &mut self.gpio,
        );
        self.uart1.tick(cycles, &mut self.gpio);
        self.spi0.tick(cycles, &mut self.gpio);
        self.spi1.tick(cycles, &mut self.gpio);
        self.adc.tick(cycles, &mut memory.xram);

        let fsys_hz = cpu.fsys_hz();
        self.usb.tick(cycles, fsys_hz, cpu.cycles, &mut memory.xram);

        let (_wdog_irq, wdog_reset) = self.wdog.tick(cycles, cpu.global_cfg, &mut cpu.clock_cfg);
        if wdog_reset {
            cpu.wdog_reset_pending = true;
        }
    }

    pub fn read_sfr(&mut self, addr: u8, rmw: bool, memory: &Memory) -> u8 {
        match addr {
            P0 => if rmw { self.gpio.read_port_latch(0) } else { self.gpio.read_port_pins(0) },
            P1 => if rmw { self.gpio.read_port_latch(1) } else { self.gpio.read_port_pins(1) },
            P2 => if rmw { self.gpio.read_port_latch(2) } else { self.gpio.read_port_pins(2) },
            P3 => if rmw { self.gpio.read_port_latch(3) } else { self.gpio.read_port_pins(3) },
            P4_OUT => self.gpio.p4_out,
            P4_IN => self.gpio.read_port_pins(4),
            P5_IN => self.gpio.read_p5_in(),
            P0_DIR => self.gpio.ports[0].dir,
            P0_PU => self.gpio.ports[0].pu,
            P1_IE => self.gpio.p1_ie,
            P1_DIR => self.gpio.ports[1].dir,
            P1_PU => self.gpio.ports[1].pu,
            P2_DIR => self.gpio.ports[2].dir,
            P2_PU => self.gpio.ports[2].pu,
            P3_DIR => self.gpio.ports[3].dir,
            P3_PU => self.gpio.ports[3].pu,
            P4_DIR => self.gpio.p4_dir,
            P4_PU => self.gpio.p4_pu,
            PORT_CFG => self.gpio.port_cfg,
            PIN_FUNC => self.gpio.pin_func,
            GPIO_IE => self.gpio.gpio_ie,

            ROM_ADDR_L => memory.rom_addr_l,
            ROM_ADDR_H => memory.rom_addr_h,
            ROM_STATUS => memory.rom_status,
            ROM_DATA_L => memory.rom_data_l,
            ROM_DATA_H => memory.rom_data_h,

            SCON => self.uart0.scon,
            SBUF => self.uart0.sbuf_rx,

            WDOG_COUNT => self.wdog.count,

            _ => {
                if let Some(v) = self.timers.read_sfr(addr) {
                    return v;
                }
                if let Some(v) = self.uart1.read_sfr(addr) {
                    return v;
                }
                if let Some(v) = self.spi0.read_sfr(addr) {
                    return v;
                }
                if let Some(v) = self.spi1.read_sfr(addr) {
                    return v;
                }
                if let Some(v) = self.adc.read_sfr(addr) {
                    return v;
                }
                if let Some(v) = self.usb.read_sfr(addr) {
                    return v;
                }
                0
            }
        }
    }

    pub fn write_sfr(&mut self, addr: u8, val: u8, global_cfg: u8, clock_cfg: &mut u8, memory: &mut Memory) {
        match addr {
            P0 => self.gpio.ports[0].latch = val,
            P1 => self.gpio.ports[1].latch = val,
            P2 => self.gpio.ports[2].latch = val,
            P3 => self.gpio.ports[3].latch = val,
            P4_OUT => self.gpio.p4_out = val,
            P0_DIR => self.gpio.ports[0].dir = val,
            P0_PU => self.gpio.ports[0].pu = val,
            P1_IE => self.gpio.p1_ie = val,
            P1_DIR => self.gpio.ports[1].dir = val,
            P1_PU => self.gpio.ports[1].pu = val,
            P2_DIR => self.gpio.ports[2].dir = val,
            P2_PU => self.gpio.ports[2].pu = val,
            P3_DIR => self.gpio.ports[3].dir = val,
            P3_PU => self.gpio.ports[3].pu = val,
            P4_DIR => self.gpio.p4_dir = val,
            P4_PU => self.gpio.p4_pu = val,
            PORT_CFG => self.gpio.port_cfg = val,
            P5_IN => self.gpio.p4_cfg = val & 0x0C,
            PIN_FUNC => self.gpio.pin_func = val,
            GPIO_IE => self.gpio.gpio_ie = val,

            ROM_ADDR_L => memory.rom_addr_l = val,
            ROM_ADDR_H => memory.rom_addr_h = val,
            ROM_DATA_L => memory.rom_data_l = val,
            ROM_DATA_H => memory.rom_data_h = val,
            ROM_CTRL => memory.execute_rom_cmd(val, global_cfg),

            SCON => self.uart0.scon = val,
            SBUF => self.uart0.write_sbuf(val),

            WDOG_COUNT => self.wdog.write_count(val, clock_cfg),

            _ => {
                if self.timers.write_sfr(addr, val) {
                    return;
                }
                if self.uart1.write_sfr(addr, val) {
                    return;
                }
                if self.spi0.write_sfr(addr, val) {
                    return;
                }
                if self.spi1.write_sfr(addr, val) {
                    return;
                }
                if self.adc.write_sfr(addr, val, &mut memory.xram) {
                    return;
                }
                self.usb.write_sfr(addr, val);
            }
        }
    }

    pub fn write_sfr_bit(&mut self, byte_addr: u8, bit: u8, val: bool, global_cfg: u8, clock_cfg: &mut u8, memory: &mut Memory) {
        if byte_addr == USB_INT_FG && !val {
            self.usb.clear_int_fg_bit(bit);
            return;
        }
        if byte_addr == SPI0_STAT && !val {
            if matches!(bit, 4..=6) {
                self.spi0.stat &= !(1 << bit);
            }
            return;
        }
        let cur = self.read_sfr(byte_addr, true, memory);
        let next = if val { cur | (1 << bit) } else { cur & !(1 << bit) };
        self.write_sfr(byte_addr, next, global_cfg, clock_cfg, memory);
    }

    pub fn read_xdata(&self, addr: u16, memory: &Memory) -> u8 {
        if let Some(v) = self.usb.read_xsfr(addr) {
            return v;
        }
        if matches!(addr, 0x2880..=0x288F | 0x2980..=0x298F) {
            return memory.led_xsfr[(addr & 0x0F) as usize];
        }
        memory.xram[addr as usize]
    }

    pub fn write_xdata(&mut self, addr: u16, val: u8, memory: &mut Memory) {
        if self.usb.write_xsfr(addr, val) {
            return;
        }
        if matches!(addr, 0x2880..=0x288F | 0x2980..=0x298F) {
            memory.led_xsfr[(addr & 0x0F) as usize] = val;
            return;
        }
        memory.xram[addr as usize] = val;
    }

    pub fn is_irq_pending_raw(&self, int_no: u8, cpu: &Cpu) -> bool {
        match int_no {
            INT_NO_INT0 => (self.timers.tcon & 0x02) != 0,
            INT_NO_TMR0 => (self.timers.tcon & 0x20) != 0,
            INT_NO_INT1 => (self.timers.tcon & 0x08) != 0,
            INT_NO_TMR1 => (self.timers.tcon & 0x80) != 0,
            INT_NO_UART0 => self.uart0.irq_pending(),
            INT_NO_TMR2 => (self.timers.t2con & 0xC0) != 0,
            INT_NO_SPI0 => self.spi0.irq_pending(),
            INT_NO_TMR3 => {
                (((self.timers.t3_setup & 0x90) != 0) && ((self.timers.t3_stat & 0x10) != 0))
                    || ((self.timers.t3_setup & 0x20) != 0 && (self.timers.t3_stat & 0x20) != 0)
                    || ((self.timers.t3_setup & 0x40) != 0 && (self.timers.t3_stat & 0x40) != 0)
                    || ((self.timers.t3_ctrl & 0x10) != 0 && (self.timers.t3_stat & 0x80) != 0)
            }
            INT_NO_USB => self.usb.irq_pending(),
            INT_NO_ADC => self.adc.irq_pending(),
            INT_NO_UART1 => self.uart1.irq_pending(),
            INT_NO_PWM1 => (self.timers.pwm_ctrl & 0x90) == 0x90,
            INT_NO_GPIO => self.gpio.gpio_irq_pending,
            INT_NO_WDOG => (cpu.clock_cfg & B_WDOG_IF_TO) != 0,
            _ => false,
        }
    }

    pub fn is_irq_enabled(&self, int_no: u8, cpu: &Cpu) -> bool {
        match int_no {
            0..=5 => ((cpu.ie >> int_no) & 1) != 0,
            6..=13 => ((cpu.ie_ex >> (int_no - 6)) & 1) != 0,
            _ => false,
        }
    }

    pub fn is_irq_high_prio(&self, int_no: u8, cpu: &Cpu) -> bool {
        match int_no {
            0..=5 => ((cpu.ip >> int_no) & 1) != 0,
            6..=13 => ((cpu.ip_ex >> (int_no - 6)) & 1) != 0,
            _ => false,
        }
    }

    pub fn poll_interrupts(&self, cpu: &Cpu) -> Option<(u8, bool)> {
        if (cpu.ie & B_EA) == 0 || (cpu.ie & B_E_DIS) != 0 {
            return None;
        }
        // Check high priority first, then low priority, in natural priority order 0..=13
        for &high in &[true, false] {
            for int_no in 0..=13 {
                if self.is_irq_enabled(int_no, cpu)
                    && self.is_irq_high_prio(int_no, cpu) == high
                    && self.is_irq_pending_raw(int_no, cpu)
                {
                    return Some((int_no, high));
                }
            }
        }
        None
    }

    pub fn ack_interrupt(&mut self, int_no: u8, cpu: &mut Cpu) {
        match int_no {
            INT_NO_INT0 => {
                if (self.timers.tcon & 0x01) != 0 {
                    self.timers.tcon &= !0x02;
                }
            }
            INT_NO_TMR0 => self.timers.tcon &= !0x20,
            INT_NO_INT1 => {
                if (self.timers.tcon & 0x04) != 0 {
                    self.timers.tcon &= !0x08;
                }
            }
            INT_NO_TMR1 => self.timers.tcon &= !0x80,
            INT_NO_GPIO => self.gpio.gpio_irq_pending = false,
            INT_NO_WDOG => cpu.clock_cfg &= !B_WDOG_IF_TO,
            _ => {}
        }
    }
}
