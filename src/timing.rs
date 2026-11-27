#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TimingProfile {
    #[default]
    WchCh559,
}

#[derive(Debug, Clone, Copy)]
pub struct InstructionTimingInput {
    pub opcode: u8,
    pub pc: u16,
    pub target_pc: u16,
    pub branch_taken: bool,
    pub movc_addr: Option<u16>,
    pub prev_opcode: Option<u8>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct InstructionTiming {
    pub bytes: u8,
    pub cycles: u32,
    pub odd_penalty: u8,
}

/// Returns the encoded instruction length in bytes (1, 2, or 3) for every 8051/E8051 opcode.
pub fn opcode_bytes(opcode: u8) -> u8 {
    match opcode {
        // 3-byte instructions
        0x02 // LJMP addr16
        | 0x10 // JBC bit, rel
        | 0x12 // LCALL addr16
        | 0x20 // JB bit, rel
        | 0x30 // JNB bit, rel
        | 0x43 // ORL direct, #data
        | 0x53 // ANL direct, #data
        | 0x63 // XRL direct, #data
        | 0x75 // MOV direct, #data
        | 0x85 // MOV direct, direct
        | 0x90 // MOV DPTR, #data16
        | 0xB4..=0xBF // CJNE variants
        | 0xD5 // DJNZ direct, rel
        => 3,

        // 2-byte instructions
        0x01 | 0x21 | 0x41 | 0x61 | 0x81 | 0xA1 | 0xC1 | 0xE1 // AJMP addr11
        | 0x11 | 0x31 | 0x51 | 0x71 | 0x91 | 0xB1 | 0xD1 | 0xF1 // ACALL addr11
        | 0x05 // INC direct
        | 0x15 // DEC direct
        | 0x24 | 0x25 // ADD A, #data / direct
        | 0x34 | 0x35 // ADDC A, #data / direct
        | 0x40 // JC rel
        | 0x42 | 0x44 | 0x45 // ORL direct,A / A,#data / A,direct
        | 0x50 // JNC rel
        | 0x52 | 0x54 | 0x55 // ANL direct,A / A,#data / A,direct
        | 0x60 // JZ rel
        | 0x62 | 0x64 | 0x65 // XRL direct,A / A,#data / A,direct
        | 0x70 // JNZ rel
        | 0x72 // ORL C, bit
        | 0x74 | 0x76..=0x7F // MOV A/@Ri/Rn, #data
        | 0x80 // SJMP rel
        | 0x82 // ANL C, bit
        | 0x86..=0x8F // MOV direct, @Ri / Rn
        | 0x92 // MOV bit, C
        | 0x94 | 0x95 // SUBB A, #data / direct
        | 0xA0 // ORL C, /bit
        | 0xA2 // MOV C, bit
        | 0xA6..=0xAF // MOV @Ri/Rn, direct
        | 0xB0 // ANL C, /bit
        | 0xB2 // CPL bit
        | 0xC0 // PUSH direct
        | 0xC2 // CLR bit
        | 0xC5 // XCH A, direct
        | 0xD0 // POP direct
        | 0xD2 // SETB bit
        | 0xD8..=0xDF // DJNZ Rn, rel
        | 0xE5 // MOV A, direct
        | 0xF5 // MOV direct, A
        => 2,

        // 1-byte instructions (including 0xA5 MOVX @DPTR1++, A)
        _ => 1,
    }
}

/// Computes instruction execution cycles according to WCH's CH55X assembly reference
/// (for CH558/CH559 E8051 1T core, including odd-address fetch/branch penalties).
pub fn instruction_timing(
    profile: TimingProfile,
    input: InstructionTimingInput,
) -> InstructionTiming {
    let _ = (profile, input.prev_opcode);
    let bytes = opcode_bytes(input.opcode);
    let pc_odd = (input.pc & 1) as u8;
    let tgt_odd = (input.target_pc & 1) as u8;

    match input.opcode {
        // RET / RETI: 1 + 3 + (return_addr & 1) => 4 or 5 cycles
        0x22 | 0x32 => {
            let odd_penalty = tgt_odd;
            InstructionTiming {
                bytes,
                cycles: 1 + 3 + odd_penalty as u32,
                odd_penalty,
            }
        }

        // MOVC A, @A+PC / @A+DPTR: 1 + 4 + (pc & 1) + (table_addr & 1) => 5, 6, or 7 cycles
        0x83 | 0x93 => {
            let tbl_odd = (input.movc_addr.unwrap_or(0) & 1) as u8;
            let odd_penalty = pc_odd + tbl_odd;
            InstructionTiming {
                bytes,
                cycles: 1 + 4 + odd_penalty as u32,
                odd_penalty,
            }
        }

        // JMP @A+DPTR: 1 + 2 + (pc & 1) + (target_pc & 1) => 3, 4, or 5 cycles
        0x73 => {
            let odd_penalty = pc_odd + tgt_odd;
            InstructionTiming {
                bytes,
                cycles: 1 + 2 + odd_penalty as u32,
                odd_penalty,
            }
        }

        // Conditional branches with both instruction-address and target-address odd penalties:
        // JBC, JB, JNB, CJNE A,dir, DJNZ direct, DJNZ Rn
        0x10 | 0x20 | 0x30 | 0xB5 | 0xD5 | 0xD8..=0xDF => {
            if input.branch_taken {
                let odd_penalty = pc_odd + tgt_odd;
                InstructionTiming {
                    bytes,
                    cycles: bytes as u32 + 2 + odd_penalty as u32,
                    odd_penalty,
                }
            } else {
                InstructionTiming {
                    bytes,
                    cycles: bytes as u32,
                    odd_penalty: 0,
                }
            }
        }

        // Unconditional jumps and calls: bytes + 2 + (target_pc & 1)
        0x01 | 0x21 | 0x41 | 0x61 | 0x81 | 0xA1 | 0xC1 | 0xE1 // AJMP
        | 0x11 | 0x31 | 0x51 | 0x71 | 0x91 | 0xB1 | 0xD1 | 0xF1 // ACALL
        | 0x02 // LJMP
        | 0x12 // LCALL
        | 0x80 // SJMP
        => {
            let odd_penalty = tgt_odd;
            InstructionTiming {
                bytes,
                cycles: bytes as u32 + 2 + odd_penalty as u32,
                odd_penalty,
            }
        }

        // Other conditional jumps: target-address odd penalty when taken, else bytes
        0x40 | 0x50 | 0x60 | 0x70 // JC, JNC, JZ, JNZ
        | 0xB4 | 0xB6 | 0xB7 | 0xB8..=0xBF // CJNE A/#, @Ri/#, Rn/#
        => {
            if input.branch_taken {
                let odd_penalty = tgt_odd;
                InstructionTiming {
                    bytes,
                    cycles: bytes as u32 + 2 + odd_penalty as u32,
                    odd_penalty,
                }
            } else {
                InstructionTiming {
                    bytes,
                    cycles: bytes as u32,
                    odd_penalty: 0,
                }
            }
        }

        // All non-jump instructions (including MOVX, MUL AB, DIV AB, 0xA5 on CH559): cycles == bytes
        _ => InstructionTiming {
            bytes,
            cycles: bytes as u32,
            odd_penalty: 0,
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn timing_at(
        opcode: u8,
        pc: u16,
        target_pc: u16,
        branch_taken: bool,
        movc_addr: Option<u16>,
    ) -> InstructionTiming {
        instruction_timing(
            TimingProfile::WchCh559,
            InstructionTimingInput {
                opcode,
                pc,
                target_pc,
                branch_taken,
                movc_addr,
                prev_opcode: None,
            },
        )
    }

    #[test]
    fn test_opcode_bytes_matches_disassembler_for_all_256_opcodes() {
        for op in 0u16..=255 {
            let b = op as u8;
            let (_, dis_len) = crate::disasm::disassemble_one(0, |_| b);
            assert_eq!(
                opcode_bytes(b) as u16,
                dis_len,
                "byte length mismatch for opcode 0x{b:02X}"
            );
        }
    }

    #[test]
    fn test_wch_ch559_official_cycle_rules() {
        // Non-jump instructions match byte lengths (including CH559 1T MOVX/MUL/DIV/0xA5)
        assert_eq!(timing_at(0x00, 0x0101, 0x0102, false, None).cycles, 1); // NOP
        assert_eq!(timing_at(0xE0, 0x0101, 0x0102, false, None).cycles, 1); // MOVX A,@DPTR
        assert_eq!(timing_at(0xF0, 0x0100, 0x0101, false, None).cycles, 1); // MOVX @DPTR,A
        assert_eq!(timing_at(0xA4, 0x0100, 0x0101, false, None).cycles, 1); // MUL AB
        assert_eq!(timing_at(0x84, 0x0100, 0x0101, false, None).cycles, 1); // DIV AB
        assert_eq!(timing_at(0xA5, 0x0101, 0x0102, false, None).cycles, 1); // 0xA5
        assert_eq!(timing_at(0xC0, 0x0100, 0x0102, false, None).cycles, 2); // PUSH
        assert_eq!(timing_at(0xD0, 0x0100, 0x0102, false, None).cycles, 2); // POP
        assert_eq!(timing_at(0xA3, 0x0100, 0x0101, false, None).cycles, 1); // INC DPTR
        assert_eq!(timing_at(0x75, 0x0100, 0x0103, false, None).cycles, 3); // MOV dir,#data

        // Unconditional jumps/calls depend on target parity
        assert_eq!(timing_at(0x02, 0x0000, 0x0100, true, None).cycles, 5); // LJMP even
        assert_eq!(timing_at(0x02, 0x0000, 0x0101, true, None).cycles, 6); // LJMP odd
        assert_eq!(timing_at(0x80, 0x0000, 0x0100, true, None).cycles, 4); // SJMP even
        assert_eq!(timing_at(0x80, 0x0001, 0x0101, true, None).cycles, 5); // SJMP odd target

        // DJNZ Rn: 2 if not taken, 4/5/6 depending on pc & target parity when taken
        assert_eq!(timing_at(0xDF, 0x0101, 0x0103, false, None).cycles, 2);
        assert_eq!(timing_at(0xDF, 0x0100, 0x00F0, true, None).cycles, 4);
        assert_eq!(timing_at(0xDF, 0x0101, 0x00F0, true, None).cycles, 5);
        assert_eq!(timing_at(0xDF, 0x0101, 0x00F1, true, None).cycles, 6);

        // JB / JNB / DJNZ dir: 3 if not taken, 5/6/7 when taken
        assert_eq!(timing_at(0x30, 0x0101, 0x0104, false, None).cycles, 3);
        assert_eq!(timing_at(0x30, 0x0100, 0x0200, true, None).cycles, 5);
        assert_eq!(timing_at(0x30, 0x0101, 0x0200, true, None).cycles, 6);
        assert_eq!(timing_at(0x30, 0x0101, 0x0201, true, None).cycles, 7);

        // RET / RETI: 4 (even return) / 5 (odd return)
        assert_eq!(timing_at(0x22, 0x0101, 0x0200, true, None).cycles, 4);
        assert_eq!(timing_at(0x32, 0x0100, 0x0201, true, None).cycles, 5);

        // MOVC: 5 (even pc, even tbl) / 6 (mixed) / 7 (both odd)
        assert_eq!(timing_at(0x93, 0x0100, 0x0101, false, Some(0x0300)).cycles, 5);
        assert_eq!(timing_at(0x93, 0x0101, 0x0102, false, Some(0x0300)).cycles, 6);
        assert_eq!(timing_at(0x83, 0x0101, 0x0102, false, Some(0x0301)).cycles, 7);
    }
}
