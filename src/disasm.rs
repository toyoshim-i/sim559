use crate::sfr::sfr_name;

fn fmt_direct(addr: u8) -> String {
    if let Some(name) = sfr_name(addr) {
        format!("{name}(0x{addr:02X})")
    } else {
        format!("0x{addr:02X}")
    }
}

fn fmt_bit(bit_addr: u8) -> String {
    if bit_addr < 0x80 {
        let byte_addr = 0x20 + (bit_addr >> 3);
        let bit = bit_addr & 7;
        format!("0x{byte_addr:02X}.{bit}")
    } else {
        let byte_addr = bit_addr & 0xF8;
        let bit = bit_addr & 7;
        if let Some(name) = sfr_name(byte_addr) {
            format!("{name}.{bit}")
        } else {
            format!("0x{byte_addr:02X}.{bit}")
        }
    }
}

fn rel_target(pc: u16, len: u16, rel: u8) -> u16 {
    pc.wrapping_add(len).wrapping_add(rel as i8 as i16 as u16)
}

fn ajmp_target(pc: u16, opcode: u8, lo: u8) -> u16 {
    let next_pc = pc.wrapping_add(2);
    (next_pc & 0xF800) | (((opcode as u16) >> 5) << 8) | (lo as u16)
}

/// Disassemble one instruction at `pc` from `read_code`. Returns `(mnemonic, byte_length)`.
pub fn disassemble_one<F>(pc: u16, read_code: F) -> (String, u16)
where
    F: Fn(u16) -> u8,
{
    let op = read_code(pc);
    let b1 = read_code(pc.wrapping_add(1));
    let b2 = read_code(pc.wrapping_add(2));

    match op {
        0x00 => ("NOP".to_string(), 1),
        0x01 | 0x21 | 0x41 | 0x61 | 0x81 | 0xA1 | 0xC1 | 0xE1 => {
            (format!("AJMP 0x{:04X}", ajmp_target(pc, op, b1)), 2)
        }
        0x02 => (format!("LJMP 0x{:04X}", u16::from_be_bytes([b1, b2])), 3),
        0x03 => ("RR A".to_string(), 1),
        0x04 => ("INC A".to_string(), 1),
        0x05 => (format!("INC {}", fmt_direct(b1)), 2),
        0x06 | 0x07 => (format!("INC @R{}", op & 1), 1),
        0x08..=0x0F => (format!("INC R{}", op & 7), 1),
        0x10 => (
            format!("JBC {}, 0x{:04X}", fmt_bit(b1), rel_target(pc, 3, b2)),
            3,
        ),
        0x11 | 0x31 | 0x51 | 0x71 | 0x91 | 0xB1 | 0xD1 | 0xF1 => {
            (format!("ACALL 0x{:04X}", ajmp_target(pc, op, b1)), 2)
        }
        0x12 => (format!("LCALL 0x{:04X}", u16::from_be_bytes([b1, b2])), 3),
        0x13 => ("RRC A".to_string(), 1),
        0x14 => ("DEC A".to_string(), 1),
        0x15 => (format!("DEC {}", fmt_direct(b1)), 2),
        0x16 | 0x17 => (format!("DEC @R{}", op & 1), 1),
        0x18..=0x1F => (format!("DEC R{}", op & 7), 1),
        0x20 => (
            format!("JB {}, 0x{:04X}", fmt_bit(b1), rel_target(pc, 3, b2)),
            3,
        ),
        0x22 => ("RET".to_string(), 1),
        0x23 => ("RL A".to_string(), 1),
        0x24 => (format!("ADD A, #0x{b1:02X}"), 2),
        0x25 => (format!("ADD A, {}", fmt_direct(b1)), 2),
        0x26 | 0x27 => (format!("ADD A, @R{}", op & 1), 1),
        0x28..=0x2F => (format!("ADD A, R{}", op & 7), 1),
        0x30 => (
            format!("JNB {}, 0x{:04X}", fmt_bit(b1), rel_target(pc, 3, b2)),
            3,
        ),
        0x32 => ("RETI".to_string(), 1),
        0x33 => ("RLC A".to_string(), 1),
        0x34 => (format!("ADDC A, #0x{b1:02X}"), 2),
        0x35 => (format!("ADDC A, {}", fmt_direct(b1)), 2),
        0x36 | 0x37 => (format!("ADDC A, @R{}", op & 1), 1),
        0x38..=0x3F => (format!("ADDC A, R{}", op & 7), 1),
        0x40 => (format!("JC 0x{:04X}", rel_target(pc, 2, b1)), 2),
        0x42 => (format!("ORL {}, A", fmt_direct(b1)), 2),
        0x43 => (format!("ORL {}, #0x{b2:02X}", fmt_direct(b1)), 3),
        0x44 => (format!("ORL A, #0x{b1:02X}"), 2),
        0x45 => (format!("ORL A, {}", fmt_direct(b1)), 2),
        0x46 | 0x47 => (format!("ORL A, @R{}", op & 1), 1),
        0x48..=0x4F => (format!("ORL A, R{}", op & 7), 1),
        0x50 => (format!("JNC 0x{:04X}", rel_target(pc, 2, b1)), 2),
        0x52 => (format!("ANL {}, A", fmt_direct(b1)), 2),
        0x53 => (format!("ANL {}, #0x{b2:02X}", fmt_direct(b1)), 3),
        0x54 => (format!("ANL A, #0x{b1:02X}"), 2),
        0x55 => (format!("ANL A, {}", fmt_direct(b1)), 2),
        0x56 | 0x57 => (format!("ANL A, @R{}", op & 1), 1),
        0x58..=0x5F => (format!("ANL A, R{}", op & 7), 1),
        0x60 => (format!("JZ 0x{:04X}", rel_target(pc, 2, b1)), 2),
        0x62 => (format!("XRL {}, A", fmt_direct(b1)), 2),
        0x63 => (format!("XRL {}, #0x{b2:02X}", fmt_direct(b1)), 3),
        0x64 => (format!("XRL A, #0x{b1:02X}"), 2),
        0x65 => (format!("XRL A, {}", fmt_direct(b1)), 2),
        0x66 | 0x67 => (format!("XRL A, @R{}", op & 1), 1),
        0x68..=0x6F => (format!("XRL A, R{}", op & 7), 1),
        0x70 => (format!("JNZ 0x{:04X}", rel_target(pc, 2, b1)), 2),
        0x72 => (format!("ORL C, {}", fmt_bit(b1)), 2),
        0x73 => ("JMP @A+DPTR".to_string(), 1),
        0x74 => (format!("MOV A, #0x{b1:02X}"), 2),
        0x75 => (format!("MOV {}, #0x{b2:02X}", fmt_direct(b1)), 3),
        0x76 | 0x77 => (format!("MOV @R{}, #0x{b1:02X}", op & 1), 2),
        0x78..=0x7F => (format!("MOV R{}, #0x{b1:02X}", op & 7), 2),
        0x80 => (format!("SJMP 0x{:04X}", rel_target(pc, 2, b1)), 2),
        0x82 => (format!("ANL C, {}", fmt_bit(b1)), 2),
        0x83 => ("MOVC A, @A+PC".to_string(), 1),
        0x84 => ("DIV AB".to_string(), 1),
        0x85 => (format!("MOV {}, {}", fmt_direct(b2), fmt_direct(b1)), 3),
        0x86 | 0x87 => (format!("MOV {}, @R{}", fmt_direct(b1), op & 1), 2),
        0x88..=0x8F => (format!("MOV {}, R{}", fmt_direct(b1), op & 7), 2),
        0x90 => (
            format!("MOV DPTR, #0x{:04X}", u16::from_be_bytes([b1, b2])),
            3,
        ),
        0x92 => (format!("MOV {}, C", fmt_bit(b1)), 2),
        0x93 => ("MOVC A, @A+DPTR".to_string(), 1),
        0x94 => (format!("SUBB A, #0x{b1:02X}"), 2),
        0x95 => (format!("SUBB A, {}", fmt_direct(b1)), 2),
        0x96 | 0x97 => (format!("SUBB A, @R{}", op & 1), 1),
        0x98..=0x9F => (format!("SUBB A, R{}", op & 7), 1),
        0xA0 => (format!("ORL C, /{}", fmt_bit(b1)), 2),
        0xA2 => (format!("MOV C, {}", fmt_bit(b1)), 2),
        0xA3 => ("INC DPTR".to_string(), 1),
        0xA4 => ("MUL AB".to_string(), 1),
        0xA5 => ("MOVX @DPTR1++, A ; 0xA5".to_string(), 1),
        0xA6 | 0xA7 => (format!("MOV @R{}, {}", op & 1, fmt_direct(b1)), 2),
        0xA8..=0xAF => (format!("MOV R{}, {}", op & 7, fmt_direct(b1)), 2),
        0xB0 => (format!("ANL C, /{}", fmt_bit(b1)), 2),
        0xB2 => (format!("CPL {}", fmt_bit(b1)), 2),
        0xB3 => ("CPL C".to_string(), 1),
        0xB4 => (
            format!("CJNE A, #0x{b1:02X}, 0x{:04X}", rel_target(pc, 3, b2)),
            3,
        ),
        0xB5 => (
            format!("CJNE A, {}, 0x{:04X}", fmt_direct(b1), rel_target(pc, 3, b2)),
            3,
        ),
        0xB6 | 0xB7 => (
            format!("CJNE @R{}, #0x{b1:02X}, 0x{:04X}", op & 1, rel_target(pc, 3, b2)),
            3,
        ),
        0xB8..=0xBF => (
            format!("CJNE R{}, #0x{b1:02X}, 0x{:04X}", op & 7, rel_target(pc, 3, b2)),
            3,
        ),
        0xC0 => (format!("PUSH {}", fmt_direct(b1)), 2),
        0xC2 => (format!("CLR {}", fmt_bit(b1)), 2),
        0xC3 => ("CLR C".to_string(), 1),
        0xC4 => ("SWAP A".to_string(), 1),
        0xC5 => (format!("XCH A, {}", fmt_direct(b1)), 2),
        0xC6 | 0xC7 => (format!("XCH A, @R{}", op & 1), 1),
        0xC8..=0xCF => (format!("XCH A, R{}", op & 7), 1),
        0xD0 => (format!("POP {}", fmt_direct(b1)), 2),
        0xD2 => (format!("SETB {}", fmt_bit(b1)), 2),
        0xD3 => ("SETB C".to_string(), 1),
        0xD4 => ("DA A".to_string(), 1),
        0xD5 => (
            format!("DJNZ {}, 0x{:04X}", fmt_direct(b1), rel_target(pc, 3, b2)),
            3,
        ),
        0xD6 | 0xD7 => (format!("XCHD A, @R{}", op & 1), 1),
        0xD8..=0xDF => (
            format!("DJNZ R{}, 0x{:04X}", op & 7, rel_target(pc, 2, b1)),
            2,
        ),
        0xE0 => ("MOVX A, @DPTR".to_string(), 1),
        0xE2 | 0xE3 => (format!("MOVX A, @R{}", op & 1), 1),
        0xE4 => ("CLR A".to_string(), 1),
        0xE5 => (format!("MOV A, {}", fmt_direct(b1)), 2),
        0xE6 | 0xE7 => (format!("MOV A, @R{}", op & 1), 1),
        0xE8..=0xEF => (format!("MOV A, R{}", op & 7), 1),
        0xF0 => ("MOVX @DPTR, A".to_string(), 1),
        0xF2 | 0xF3 => (format!("MOVX @R{}, A", op & 1), 1),
        0xF4 => ("CPL A".to_string(), 1),
        0xF5 => (format!("MOV {}, A", fmt_direct(b1)), 2),
        0xF6 | 0xF7 => (format!("MOV @R{}, A", op & 1), 1),
        0xF8..=0xFF => (format!("MOV R{}, A", op & 7), 1),
    }
}
