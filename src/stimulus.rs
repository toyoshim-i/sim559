use serde::{Deserialize, Serialize};
use std::fs;
use std::path::Path;
use thiserror::Error;

#[derive(Debug, Error)]
pub enum StimulusError {
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
    #[error("Invalid stimulus JSON: {0}")]
    Json(#[from] serde_json::Error),
    #[error("Invalid stimulus event #{index}: {reason}")]
    Validation { index: usize, reason: String },
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct StimulusFile {
    pub events: Vec<StimulusEvent>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct StimulusEvent {
    #[serde(default)]
    pub time_ns: Option<f64>,
    #[serde(default)]
    pub time_us: Option<f64>,
    #[serde(default)]
    pub time_ms: Option<f64>,
    #[serde(default)]
    pub cycle: Option<u64>,
    #[serde(flatten)]
    pub action: StimulusAction,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum StimulusAction {
    SetPin {
        port: u8,
        pin: u8,
        state: String,
    },
    UartRx {
        uart: u8,
        #[serde(default)]
        data: Option<String>,
        #[serde(default)]
        hex: Option<String>,
    },
    SpiRx {
        spi: u8,
        bytes: Vec<u8>,
    },
    SetAdc {
        channel: u8,
        #[serde(default)]
        value: Option<u16>,
        #[serde(default)]
        mv: Option<u16>,
    },
    UsbBusReset,
    UsbSuspend {
        suspended: bool,
    },
    UsbDeviceTransfer {
        token: String,
        ep: u8,
        #[serde(default)]
        hex: Option<String>,
    },
    UsbHostAttach {
        port: u8,
        attached: bool,
        #[serde(default)]
        low_speed: Option<bool>,
    },
    UsbHostResponse {
        handshake: String,
        #[serde(default)]
        hex: Option<String>,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum TriggerAt {
    TimePs(u128),
    Cycle(u64),
}

#[derive(Debug, Clone)]
pub struct ScheduledEvent {
    pub seq: usize,
    pub trigger: TriggerAt,
    pub action: StimulusAction,
}

#[derive(Debug, Clone, Default)]
pub struct StimulusQueue {
    events: Vec<ScheduledEvent>,
    next_seq: usize,
    pub executed_count: usize,
}

impl StimulusQueue {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn clear(&mut self) {
        self.events.clear();
    }

    pub fn pending_count(&self) -> usize {
        self.events.len()
    }

    pub fn load_file(&mut self, path: impl AsRef<Path>, clear_existing: bool) -> Result<usize, StimulusError> {
        let content = fs::read_to_string(path)?;
        self.load_json(&content, clear_existing)
    }

    pub fn load_json(&mut self, json_str: &str, clear_existing: bool) -> Result<usize, StimulusError> {
        let parsed: StimulusFile = serde_json::from_str(json_str)?;
        if clear_existing {
            self.clear();
        }
        let mut added = 0usize;
        for (idx, ev) in parsed.events.into_iter().enumerate() {
            let trigger = if let Some(cyc) = ev.cycle {
                TriggerAt::Cycle(cyc)
            } else if let Some(ns) = ev.time_ns {
                if !ns.is_finite() || ns < 0.0 {
                    return Err(StimulusError::Validation {
                        index: idx,
                        reason: "time_ns must be a finite value >= 0".to_string(),
                    });
                }
                TriggerAt::TimePs((ns * 1000.0).round() as u128)
            } else if let Some(us) = ev.time_us {
                if !us.is_finite() || us < 0.0 {
                    return Err(StimulusError::Validation {
                        index: idx,
                        reason: "time_us must be a finite value >= 0".to_string(),
                    });
                }
                TriggerAt::TimePs((us * 1_000_000.0).round() as u128)
            } else if let Some(ms) = ev.time_ms {
                if !ms.is_finite() || ms < 0.0 {
                    return Err(StimulusError::Validation {
                        index: idx,
                        reason: "time_ms must be a finite value >= 0".to_string(),
                    });
                }
                TriggerAt::TimePs((ms * 1_000_000_000.0).round() as u128)
            } else {
                TriggerAt::TimePs(0)
            };

            let seq = self.next_seq;
            self.next_seq += 1;
            self.events.push(ScheduledEvent {
                seq,
                trigger,
                action: ev.action,
            });
            added += 1;
        }
        Ok(added)
    }

    pub fn pop_due(&mut self, time_ps: u128, cycles: u64) -> Vec<StimulusAction> {
        let mut due = Vec::new();
        let mut remaining = Vec::with_capacity(self.events.len());
        let mut matched: Vec<ScheduledEvent> = Vec::new();

        for ev in self.events.drain(..) {
            let is_due = match ev.trigger {
                TriggerAt::TimePs(t) => time_ps >= t,
                TriggerAt::Cycle(c) => cycles >= c,
            };
            if is_due {
                matched.push(ev);
            } else {
                remaining.push(ev);
            }
        }
        matched.sort_by_key(|e| e.seq);
        self.events = remaining;
        self.executed_count += matched.len();
        for ev in matched {
            due.push(ev.action);
        }
        due
    }
}
