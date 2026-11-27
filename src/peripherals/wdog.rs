use crate::sfr::{B_WDOG_EN, B_WDOG_IF_TO};

#[derive(Debug, Clone)]
pub struct Watchdog {
    pub count: u8,
    cycle_acc: u32,
}

impl Default for Watchdog {
    fn default() -> Self {
        Self::new()
    }
}

impl Watchdog {
    pub fn new() -> Self {
        Self {
            count: 0,
            cycle_acc: 0,
        }
    }

    pub fn reset(&mut self) {
        self.count = 0;
        self.cycle_acc = 0;
    }

    pub fn write_count(&mut self, val: u8, clock_cfg: &mut u8) {
        self.count = val;
        self.cycle_acc = 0;
        *clock_cfg &= !B_WDOG_IF_TO;
    }

    /// Tick watchdog at Fsys / 262144. Returns `(irq_pending, reset_requested)`.
    pub fn tick(&mut self, cycles: u32, global_cfg: u8, clock_cfg: &mut u8) -> (bool, bool) {
        self.cycle_acc += cycles;
        let mut reset_req = false;
        while self.cycle_acc >= 262_144 {
            self.cycle_acc -= 262_144;
            let (next, ovf) = self.count.overflowing_add(1);
            self.count = next;
            if ovf {
                *clock_cfg |= B_WDOG_IF_TO;
                if (global_cfg & B_WDOG_EN) != 0 {
                    reset_req = true;
                }
            }
        }
        let irq = (*clock_cfg & B_WDOG_IF_TO) != 0;
        (irq, reset_req)
    }
}
