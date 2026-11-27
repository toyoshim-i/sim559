use std::fs;
use std::path::Path;
use thiserror::Error;

#[derive(Debug, Error)]
pub enum LoaderError {
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
    #[error("E002: Invalid Intel HEX at line {line}: {reason}")]
    InvalidHex { line: usize, reason: String },
    #[error("Binary image exceeds 64 KB code address space (base=0x{base_addr:04X}, len={len})")]
    ImageTooLarge { base_addr: u16, len: usize },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FirmwareFormat {
    Auto,
    Hex,
    Bin,
}

impl FirmwareFormat {
    pub fn from_str_opt(s: Option<&str>) -> Self {
        match s.map(|v| v.to_ascii_lowercase()).as_deref() {
            Some("hex") | Some("ihx") | Some("ihex") => FirmwareFormat::Hex,
            Some("bin") | Some("raw") => FirmwareFormat::Bin,
            _ => FirmwareFormat::Auto,
        }
    }
}

/// Parsed firmware image consisting of contiguous address segments.
#[derive(Debug, Clone)]
pub struct FirmwareImage {
    pub segments: Vec<(u16, Vec<u8>)>,
    pub total_bytes: usize,
    pub min_addr: u16,
    pub max_addr: u16,
}

impl FirmwareImage {
    pub fn from_segments(segments: Vec<(u16, Vec<u8>)>) -> Self {
        let mut total_bytes = 0usize;
        let mut min_addr = u16::MAX;
        let mut max_addr = 0u16;
        for (addr, data) in &segments {
            if !data.is_empty() {
                total_bytes += data.len();
                min_addr = min_addr.min(*addr);
                let end = addr.saturating_add((data.len().saturating_sub(1)) as u16);
                max_addr = max_addr.max(end);
            }
        }
        if total_bytes == 0 {
            min_addr = 0;
        }
        Self {
            segments,
            total_bytes,
            min_addr,
            max_addr,
        }
    }
}

pub fn load_firmware_file(
    path: impl AsRef<Path>,
    format: FirmwareFormat,
    base_addr: u16,
) -> Result<FirmwareImage, LoaderError> {
    let path = path.as_ref();
    let bytes = fs::read(path)?;
    let detected = match format {
        FirmwareFormat::Auto => {
            let ext = path
                .extension()
                .and_then(|e| e.to_str())
                .map(|e| e.to_ascii_lowercase());
            if matches!(ext.as_deref(), Some("hex") | Some("ihx") | Some("ihex")) {
                FirmwareFormat::Hex
            } else if matches!(ext.as_deref(), Some("bin") | Some("raw")) {
                FirmwareFormat::Bin
            } else if bytes.iter().find(|&&b| !b.is_ascii_whitespace()) == Some(&b':') {
                FirmwareFormat::Hex
            } else {
                FirmwareFormat::Bin
            }
        }
        other => other,
    };

    match detected {
        FirmwareFormat::Hex => {
            let text = String::from_utf8(bytes).map_err(|_| LoaderError::InvalidHex {
                line: 1,
                reason: "File is not valid UTF-8 Intel HEX".to_string(),
            })?;
            parse_intel_hex(&text)
        }
        FirmwareFormat::Bin | FirmwareFormat::Auto => {
            if (base_addr as usize) + bytes.len() > 65536 {
                return Err(LoaderError::ImageTooLarge {
                    base_addr,
                    len: bytes.len(),
                });
            }
            Ok(FirmwareImage::from_segments(vec![(base_addr, bytes)]))
        }
    }
}

pub fn parse_intel_hex(text: &str) -> Result<FirmwareImage, LoaderError> {
    let mut segments: Vec<(u16, Vec<u8>)> = Vec::new();
    let mut upper_addr: u32 = 0;
    let mut saw_eof = false;

    for (idx, raw_line) in text.lines().enumerate() {
        let line_no = idx + 1;
        let line = raw_line.trim();
        if line.is_empty() {
            continue;
        }
        if !line.starts_with(':') {
            return Err(LoaderError::InvalidHex {
                line: line_no,
                reason: "Record does not start with ':'".to_string(),
            });
        }
        let hex = &line[1..];
        if hex.len() < 10 || hex.len() % 2 != 0 {
            return Err(LoaderError::InvalidHex {
                line: line_no,
                reason: "Invalid record length".to_string(),
            });
        }

        let mut raw = Vec::with_capacity(hex.len() / 2);
        for i in (0..hex.len()).step_by(2) {
            let byte = u8::from_str_radix(&hex[i..i + 2], 16).map_err(|_| {
                LoaderError::InvalidHex {
                    line: line_no,
                    reason: format!("Invalid hex byte '{}'", &hex[i..i + 2]),
                }
            })?;
            raw.push(byte);
        }

        let byte_count = raw[0] as usize;
        if raw.len() != byte_count + 5 {
            return Err(LoaderError::InvalidHex {
                line: line_no,
                reason: format!(
                    "Byte count mismatch: header={}, payload={}",
                    byte_count,
                    raw.len().saturating_sub(5)
                ),
            });
        }

        let checksum_sum: u8 = raw.iter().fold(0u8, |acc, &b| acc.wrapping_add(b));
        if checksum_sum != 0 {
            return Err(LoaderError::InvalidHex {
                line: line_no,
                reason: "Checksum mismatch".to_string(),
            });
        }

        let offset = u16::from_be_bytes([raw[1], raw[2]]);
        let rec_type = raw[3];
        let payload = &raw[4..4 + byte_count];

        match rec_type {
            0x00 => {
                let full_addr = upper_addr.wrapping_add(offset as u32);
                if full_addr > 0xFFFF {
                    continue;
                }
                let addr = full_addr as u16;
                if let Some((last_addr, last_data)) = segments.last_mut() {
                    if (*last_addr as usize) + last_data.len() == addr as usize {
                        last_data.extend_from_slice(payload);
                        continue;
                    }
                }
                segments.push((addr, payload.to_vec()));
            }
            0x01 => {
                saw_eof = true;
                break;
            }
            0x02 => {
                if payload.len() != 2 {
                    return Err(LoaderError::InvalidHex {
                        line: line_no,
                        reason: "Extended segment address record must have 2 bytes".to_string(),
                    });
                }
                upper_addr = (u16::from_be_bytes([payload[0], payload[1]]) as u32) << 4;
            }
            0x04 => {
                if payload.len() != 2 {
                    return Err(LoaderError::InvalidHex {
                        line: line_no,
                        reason: "Extended linear address record must have 2 bytes".to_string(),
                    });
                }
                upper_addr = (u16::from_be_bytes([payload[0], payload[1]]) as u32) << 16;
            }
            0x03 | 0x05 => {}
            other => {
                return Err(LoaderError::InvalidHex {
                    line: line_no,
                    reason: format!("Unsupported record type 0x{other:02X}"),
                });
            }
        }
    }

    if !saw_eof && segments.is_empty() {
        return Err(LoaderError::InvalidHex {
            line: 1,
            reason: "No valid Intel HEX records found".to_string(),
        });
    }

    Ok(FirmwareImage::from_segments(segments))
}

pub fn decode_hex_bytes(s: &str) -> Result<Vec<u8>, String> {
    let cleaned: String = s.chars().filter(|c| !c.is_whitespace() && *c != ',' && *c != ':').collect();
    if !cleaned.len().is_multiple_of(2) {
        return Err("Hex string must have an even number of digits".to_string());
    }
    let mut out = Vec::with_capacity(cleaned.len() / 2);
    for i in (0..cleaned.len()).step_by(2) {
        let b = u8::from_str_radix(&cleaned[i..i + 2], 16)
            .map_err(|_| format!("Invalid hex byte '{}'", &cleaned[i..i + 2]))?;
        out.push(b);
    }
    Ok(out)
}
