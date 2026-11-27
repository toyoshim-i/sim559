use sim559::cpu::ResetKind;
use sim559::sim::{RunConfig, Simulator, StopReason};

#[test]
fn test_alu_flags_mul_div_da() {
    let mut sim = Simulator::new();
    // Program:
    // 0000: MOV A, #0x99      (74 99)
    // 0002: ADD A, #0x01      (24 01) -> A=0x9A, AC=0, CY=0
    // 0004: DA A              (D4)    -> A=0x00, CY=1
    // 0005: MOV B, #0x05      (75 F0 05)
    // 0008: MOV A, #0x11      (74 11) -> 17
    // 000A: MUL AB            (A4)    -> A=85 (0x55), B=0
    // 000B: MOV B, #0x04      (75 F0 04)
    // 000E: DIV AB            (84)    -> A=21 (0x15), B=1
    // 000F: SJMP $            (80 FE)
    let code = [
        0x74, 0x99, 0x24, 0x01, 0xD4, 0x75, 0xF0, 0x05, 0x74, 0x11, 0xA4, 0x75, 0xF0, 0x04, 0x84,
        0x80, 0xFE,
    ];
    sim.load_binary(&code, 0, true);
    let out = sim.run(RunConfig {
        max_instructions: Some(50),
        stop_on_halt: true,
        ..Default::default()
    });
    assert!(matches!(out.stop_reason, StopReason::HaltLoop { pc: 0x000F }));
    assert_eq!(sim.cpu.acc, 21);
    assert_eq!(sim.cpu.b, 1);
    assert_eq!(sim.cpu.psw & 0x84, 0); // CY=0, OV=0 after DIV
}

#[test]
fn test_dual_dptr_auto_inc_and_iram_vs_sfr() {
    let mut sim = Simulator::new();
    // Set XRAM[0x0100] = 0x42, XRAM[0x0101] = 0x99
    // Program:
    // MOV DPTR, #0x0100       (90 01 00)
    // MOV XBUS_AUX, #0x04     (75 A2 04) -> bDPTR_AUTO_INC=1, DPS=0
    // MOVX A, @DPTR           (E0)       -> A=0x42, DPTR0 becomes 0x0101
    // MOV R0, #0xA2           (78 A2)    -> indirect access to 0xA2 hits IRAM, NOT XBUS_AUX!
    // MOV @R0, A              (F6)       -> IRAM[0xA2] = 0x42
    // INC XBUS_AUX (via ORL)  (43 A2 01) -> DPS=1 (select DPTR1)
    // MOV DPTR, #0x0200       (90 02 00) -> DPTR1 = 0x0200
    // MOV A, #0x77            (74 77)
    // MOVX @DPTR, A           (F0)       -> XRAM[0x0200] = 0x77, DPTR1 = 0x0201
    // SJMP $                  (80 FE)
    let code = [
        0x90, 0x01, 0x00, 0x75, 0xA2, 0x04, 0xE0, 0x78, 0xA2, 0xF6, 0x43, 0xA2, 0x01, 0x90, 0x02,
        0x00, 0x74, 0x77, 0xF0, 0x80, 0xFE,
    ];
    sim.load_binary(&code, 0, true);
    sim.memory.xram[0x0100] = 0x42;
    sim.memory.xram[0x0101] = 0x99;

    let out = sim.run(RunConfig {
        max_instructions: Some(50),
        stop_on_halt: true,
        ..Default::default()
    });
    assert!(matches!(out.stop_reason, StopReason::HaltLoop { .. }));
    assert_eq!(sim.cpu.dptr[0], 0x0101);
    assert_eq!(sim.cpu.dptr[1], 0x0201);
    assert_eq!(sim.memory.read_iram(0xA2), 0x42);
    assert_eq!(sim.memory.xram[0x0200], 0x77);
}

#[test]
fn test_safe_mode_and_clock_48mhz() {
    let mut sim = Simulator::new();
    assert_eq!(sim.cpu.fsys_hz(), 12_000_000);

    // Attempt write without safe mode (should be ignored)
    // MOV CLOCK_CFG, #0x86    (75 B3 86)
    // Write safe mode 0x55, 0xAA, then CLOCK_CFG = 0x86, PLL_CFG = 0xD8, SAFE_MOD = 0
    // MOV SAFE_MOD, #0x55     (75 A1 55)
    // MOV SAFE_MOD, #0xAA     (75 A1 AA)
    // MOV CLOCK_CFG, #0x86    (75 B3 86)
    // MOV PLL_CFG, #0xD8      (75 B2 D8)
    // MOV SAFE_MOD, #0x00     (75 A1 00)
    // SJMP $                  (80 FE)
    let code = [
        0x75, 0xB3, 0x86, 0x75, 0xA1, 0x55, 0x75, 0xA1, 0xAA, 0x75, 0xB3, 0x86, 0x75, 0xB2, 0xD8,
        0x75, 0xA1, 0x00, 0x80, 0xFE,
    ];
    sim.load_binary(&code, 0, true);

    // Step first instruction (without safe mode)
    sim.run(RunConfig {
        max_instructions: Some(1),
        stop_on_halt: false,
        ..Default::default()
    });
    assert_eq!(sim.cpu.fsys_hz(), 12_000_000);

    let out = sim.run(RunConfig {
        max_instructions: Some(20),
        stop_on_halt: true,
        ..Default::default()
    });
    assert!(matches!(out.stop_reason, StopReason::HaltLoop { .. }));
    assert_eq!(sim.cpu.fsys_hz(), 48_000_000);
    assert!(!sim.cpu.safe_mode_active());
}

#[test]
fn test_port_rmw_reads_latch_not_pin() {
    let mut sim = Simulator::new();
    // P1 is open-drain (PORT_CFG.1 = 1), P1_PU = 0xFF, P1.0 latch = 1, P1.1 latch = 1.
    // External drives P1.0 LOW!
    // If firmware does SETB P1.1 (which is RMW on P1 byte), P1.0 latch MUST stay 1!
    // Whereas MOV A, P1 reads the physical pins (so bit 0 is 0).
    // 0000: MOV PORT_CFG, #0x02  (75 C6 02)
    // 0003: CLR P1.1             (C2 91) -> P1.1 latch = 0
    // 0005: SETB P1.1            (D2 91) -> RMW reads P1 latch (0xFD), sets bit 1 -> 0xFF!
    // 0007: MOV A, P1            (E5 90) -> reads physical pins (P1.0=0, P1.1=1 => 0xFE)
    // 0009: SJMP $               (80 FE)
    let code = [0x75, 0xC6, 0x02, 0xC2, 0x91, 0xD2, 0x91, 0xE5, 0x90, 0x80, 0xFE];
    sim.load_binary(&code, 0, true);
    sim.peripherals
        .gpio
        .set_external(1, 0, sim559::peripherals::gpio::PinDrive::Low);

    let out = sim.run(RunConfig {
        max_instructions: Some(20),
        stop_on_halt: true,
        ..Default::default()
    });
    assert!(matches!(out.stop_reason, StopReason::HaltLoop { .. }));
    assert_eq!(sim.peripherals.gpio.ports[1].latch, 0xFF);
    assert_eq!(sim.cpu.acc, 0xFE);
}

#[test]
fn test_interrupt_nesting_and_reti() {
    let mut sim = Simulator::new();
    // 0x0000: LJMP 0x0100          (02 01 00)
    // 0x0003 (INT0): MOV R0, #0x11; RETI (78 11 32)
    // 0x0013 (INT1): MOV R1, #0x22; RETI (79 22 32)
    // 0x0100: SETB IT0 (88.0), SETB EX0 (A8.0), SETB EX1 (A8.2), SETB PX1 (B8.2), SETB EA (A8.7)
    //         SETB IE0 (88.1), SETB IE1 (88.3) -> both pending, PX1=1 so INT1 fires first, then INT0!
    //         SJMP $
    sim.load_binary(&[0x02, 0x01, 0x00], 0x0000, true);
    sim.memory.code[0x0003..0x0006].copy_from_slice(&[0x78, 0x11, 0x32]);
    sim.memory.code[0x0013..0x0016].copy_from_slice(&[0x79, 0x22, 0x32]);
    let main_prog = [
        0xD2, 0x88, // SETB IT0
        0xD2, 0x8A, // SETB IT1
        0xD2, 0xAA, // SETB EX1
        0xD2, 0xA8, // SETB EX0
        0xD2, 0xBA, // SETB PX1 (high priority INT1)
        0xD2, 0xAF, // SETB EA
        0xD2, 0x89, // SETB IE0
        0xD2, 0x8B, // SETB IE1
        0x80, 0xFE, // SJMP $
    ];
    sim.memory.code[0x0100..0x0100 + main_prog.len()].copy_from_slice(&main_prog);
    sim.reset(ResetKind::PowerOn);

    let out = sim.run(RunConfig {
        max_instructions: Some(40),
        stop_on_halt: true,
        ..Default::default()
    });
    assert!(matches!(out.stop_reason, StopReason::HaltLoop { pc: 0x0110 }));
    assert_eq!(sim.memory.read_iram(0), 0x11);
    assert_eq!(sim.memory.read_iram(1), 0x22);
    assert!(sim.cpu.active_irq_levels.is_empty());
}

#[test]
fn test_irq_trace_disasm_latency_and_reti_inhibit() {
    use sim559::peripherals::gpio::PinDrive;

    let mut sim = Simulator::new();
    // 0x0000: LJMP 0x0100
    sim.load_binary(&[0x02, 0x01, 0x00], 0x0000, true);
    // 0x0003 (INT0): INC R0 (08); RETI (32)
    sim.memory.code[0x0003..0x0005].copy_from_slice(&[0x08, 0x32]);
    // 0x0100: MOV IE, #0x81 (75 A8 81) -> inhibits 1 instr
    // 0x0103: INC A (04)
    // 0x0104: INC A (04)
    // 0x0105: SJMP $ (80 FE)
    sim.memory.code[0x0100..0x0107]
        .copy_from_slice(&[0x75, 0xA8, 0x81, 0x04, 0x04, 0x80, 0xFE]);
    sim.reset(ResetKind::PowerOn);

    // Continuous level-triggered INT0 (IT0=0, P3.2=Low)
    sim.peripherals.gpio.set_external(3, 2, PinDrive::Low);

    // Step 1: LJMP 0x0100 (even target 0x0100 => 5 cycles under WCH CH559 timing)
    let (c1, _) = sim.step_one(false);
    assert_eq!(c1, 5);
    assert_eq!(sim.trace.back().unwrap().pc, 0x0000);
    // Step 2: MOV IE, #0x81 (sets irq_inhibit_one)
    let _ = sim.step_one(false);
    let t2 = sim.trace.back().unwrap().clone();
    assert_eq!(t2.pc, 0x0100);
    assert_eq!(t2.irq_taken, None);
    // Step 3: 0x0103 INC A MUST execute before INT0 fires
    let _ = sim.step_one(false);
    let t3 = sim.trace.back().unwrap().clone();
    assert_eq!(t3.pc, 0x0103);
    assert_eq!(t3.irq_taken, None);
    assert_eq!(sim.cpu.acc, 1);
    // Step 4: Now INT0 fires -> executes INC R0 at 0x0003 with +4 IRQ entry cycles
    let (c4, _) = sim.step_one(false);
    let t4 = sim.trace.back().unwrap().clone();
    assert_eq!(t4.irq_taken, Some(0));
    assert_eq!(t4.pc, 0x0003);
    assert_eq!(c4, 5); // 1 (INC R0) + 4 (IRQ entry)
    assert_eq!(t4.disasm, "INC R0");
    assert_eq!(sim.memory.read_iram(0), 1);
    // Step 5: RETI -> returns to 0x0104 and inhibits IRQ for 1 instruction
    let _ = sim.step_one(false);
    assert_eq!(sim.trace.back().unwrap().pc, 0x0004);
    assert_eq!(sim.cpu.pc, 0x0104);
    // Step 6: 0x0104 INC A MUST execute despite continuous low INT0
    let _ = sim.step_one(false);
    let t6 = sim.trace.back().unwrap().clone();
    assert_eq!(t6.pc, 0x0104);
    assert_eq!(t6.irq_taken, None);
    assert_eq!(sim.cpu.acc, 2);
    // Step 7: INT0 re-enters at 0x0003
    let _ = sim.step_one(false);
    let t7 = sim.trace.back().unwrap().clone();
    assert_eq!(t7.irq_taken, Some(0));
    assert_eq!(t7.pc, 0x0003);
    assert_eq!(t7.disasm, "INC R0");
    assert_eq!(sim.memory.read_iram(0), 2);
}

#[test]
fn test_extra_opcodes_and_sw_reset_keep() {
    use sim559::sfr::{B_SW_RESET, GLOBAL_CFG, P2, RESET_KEEP, SAFE_MOD};

    let mut sim = Simulator::new();
    let clean_prog = [
        0x90, 0x00, 0x50,       // 0x0000: MOV DPTR, #0x0050
        0x74, 0x01,             // 0x0003: MOV A, #0x01
        0x93,                   // 0x0005: MOVC A, @A+DPTR -> 0xAB
        0xF5, 0x30,             // 0x0006: MOV 0x30, A
        0x74, 0x02,             // 0x0008: MOV A, #0x02 (PC after MOVC = 0x000B; +2 = 0x000D)
        0x83,                   // 0x000A: MOVC A, @A+PC -> reads code[0x000D] = 0xCD
        0x80, 0x01,             // 0x000B: SJMP 0x000E
        0xCD,                   // 0x000D: table byte
        0xF5, 0x31,             // 0x000E: MOV 0x31, A (0xCD)
        // XCHD A, @R0
        0x78, 0x31,             // 0x0010: MOV R0, #0x31 (iram[0x31] == 0xCD)
        0x74, 0x12,             // 0x0012: MOV A, #0x12
        0xD6,                   // 0x0014: XCHD A, @R0 -> A=0x1D, iram[0x31]=0xC2
        0xF5, 0x32,             // 0x0015: MOV 0x32, A (0x1D)
        // MOVX @R0, A in pdata mode (P2=0x04, R0=0x10 -> xram[0x0410])
        0x75, P2, 0x04,         // 0x0017: MOV P2, #0x04
        0x78, 0x10,             // 0x001A: MOV R0, #0x10
        0xF2,                   // 0x001C: MOVX @R0, A -> xram[0x0410] = 0x1D
        // JBC 0x00 (bit 0 of 0x20), DJNZ R1, CJNE A
        0x75, 0x20, 0x01,       // 0x001D: MOV 0x20, #0x01
        0x10, 0x00, 0x01,       // 0x0020: JBC 0x00, +1 -> clears bit 0, jumps over NOP
        0x00,                   // 0x0023: NOP (skipped)
        0x79, 0x03,             // 0x0024: MOV R1, #0x03
        0x04,                   // 0x0026: INC A
        0xD9, 0xFD,             // 0x0027: DJNZ R1, -3 (loops 3 times: A = 0x1D + 3 = 0x20)
        0xB4, 0x99, 0x02,       // 0x0029: CJNE A, #0x99, +2 (not equal -> skips MOV A, #0x00)
        0x74, 0x00,             // 0x002C: MOV A, #0x00 (skipped)
        0xF5, RESET_KEEP,       // 0x002E: MOV RESET_KEEP, A (0x20)
        0x75, SAFE_MOD, 0x55,   // 0x0030: Safe mode unlock 1
        0x75, SAFE_MOD, 0xAA,   // 0x0033: Safe mode unlock 2
        0x75, GLOBAL_CFG, B_SW_RESET, // 0x0036: Trigger SW reset
        0x80, 0xFE,             // 0x0039: SJMP $ (unreachable)
    ];
    sim.load_binary(&clean_prog, 0x0000, true);
    sim.memory.code[0x0051] = 0xAB;
    sim.reset(ResetKind::PowerOn);

    // Run until PC wraps back to 0x0000 after B_SW_RESET
    for _ in 0..30 {
        sim.step_one(false);
        if sim.cpu.instructions > 5 && sim.cpu.pc == 0x0000 {
            break;
        }
    }
    assert_eq!(sim.cpu.pc, 0x0000);
    assert_eq!(sim.cpu.reset_keep, 0x20);
    assert_eq!(sim.memory.read_iram(0x30), 0xAB);
    assert_eq!(sim.memory.read_iram(0x31), 0xC2);
    assert_eq!(sim.memory.read_iram(0x32), 0x1D);
    assert_eq!(sim.memory.xram[0x0410], 0x1D);
    assert_eq!(sim.memory.read_iram(0x20), 0x00);
}

#[test]
fn test_ch559_opcode_a5_fast_xram_copy() {
    let mut sim = Simulator::new();
    // WCH CH55X official 0xA5 XRAM fast copy loop:
    //   0x0000: INC XBUS_AUX (05 A2) -> select DPTR1
    //   0x0002: MOV DPTR, #0x0200 (90 02 00)
    //   0x0005: DEC XBUS_AUX (15 A2) -> select DPTR0
    //   0x0007: MOV DPTR, #0x0100 (90 01 00)
    //   0x000A: MOV R7, #0x04 (7F 04)
    //   0x000C: MOVX A, @DPTR (E0)
    //   0x000D: INC DPTR (A3)
    //   0x000E: DB 0xA5 (MOVX @DPTR1++, A)
    //   0x000F: DJNZ R7, -5 (DF FB -> 0x000C)
    //   0x0011: SJMP $ (80 FE)
    let prog = [
        0x05, 0xA2, 0x90, 0x02, 0x00, 0x15, 0xA2, 0x90, 0x01, 0x00, 0x7F, 0x04, 0xE0, 0xA3, 0xA5,
        0xDF, 0xFB, 0x80, 0xFE,
    ];
    sim.load_binary(&prog, 0x0000, true);
    sim.memory.xram[0x0100..0x0104].copy_from_slice(&[0x11, 0x22, 0x33, 0x44]);

    let mut saw_a5 = false;
    for _ in 0..40 {
        let pc_before = sim.cpu.pc;
        let (cyc, stop) = sim.step_one(true);
        if pc_before == 0x000E {
            saw_a5 = true;
            assert_eq!(cyc, 1, "0xA5 must execute in 1 cycle");
            assert!(sim.trace.back().unwrap().disasm.contains("0xA5"));
        }
        if matches!(stop, Some(StopReason::HaltLoop { .. })) {
            break;
        }
    }
    assert!(saw_a5);
    assert_eq!(&sim.memory.xram[0x0200..0x0204], &[0x11, 0x22, 0x33, 0x44]);
    assert_eq!(sim.cpu.dptr[1], 0x0204);
}

#[test]
fn test_ch559_odd_address_branch_and_movc_penalties() {
    let mut sim = Simulator::new();
    // Place test sequences covering even/odd LJMP, SJMP, DJNZ, LCALL/RET, MOVC:
    // 0x0000: LJMP 0x0101 (odd target => 6T)
    sim.load_binary(&[0x02, 0x01, 0x01], 0x0000, true);
    // 0x0101: MOV R0, #0x02 (78 02) -> ends at 0x0103 (odd)
    // 0x0103: DJNZ R0, 0x0103 (DF FE: odd pc -> odd target => 6T when taken, 2T when not)
    // 0x0105: SJMP 0x0108 (80 01: even target => 4T)
    // 0x0108: LCALL 0x0200 (12 02 00: even target => 5T, pushes 0x010B [odd!])
    // 0x010B: NOP (00)
    // 0x010C: MOV DPTR, #0x0300 (90 03 00)
    // 0x010F: CLR A (E4) -> 0x0110 (even)
    // 0x0110: MOVC A, @A+DPTR (93: even pc, even table 0x0300 => 5T)
    // 0x0111: INC A (04) -> 0x0112 (even)
    // 0x0112: SJMP $ (80 FE)
    sim.memory.code[0x0101..0x0114].copy_from_slice(&[
        0x78, 0x02, // 0x0101
        0xD8, 0xFE, // 0x0103: DJNZ R0, 0x0103
        0x80, 0x01, // 0x0105: SJMP 0x0108
        0x00,       // 0x0107: padding
        0x12, 0x02, 0x00, // 0x0108: LCALL 0x0200 (ret=0x010B odd)
        0x00,       // 0x010B
        0x90, 0x03, 0x00, // 0x010C
        0xE4,       // 0x010F
        0x93,       // 0x0110: MOVC A, @A+DPTR (0x0300)
        0x04,       // 0x0111
        0x80, 0xFE, // 0x0112
    ]);
    // 0x0200: RET (22 -> returns to odd 0x010B => 5T)
    sim.memory.code[0x0200] = 0x22;
    sim.memory.code[0x0300] = 0x77;

    assert_eq!(sim.step_one(false).0, 6); // 0x0000 LJMP 0x0101 (odd target)
    assert_eq!(sim.step_one(false).0, 2); // 0x0101 MOV R0, #2
    assert_eq!(sim.step_one(false).0, 6); // 0x0103 DJNZ taken (odd->odd)
    assert_eq!(sim.trace.back().unwrap().odd_penalty, 2);
    assert_eq!(sim.step_one(false).0, 2); // 0x0103 DJNZ not taken
    assert_eq!(sim.step_one(false).0, 4); // 0x0105 SJMP 0x0108 (even target)
    assert_eq!(sim.step_one(false).0, 5); // 0x0108 LCALL 0x0200 (even target)
    assert_eq!(sim.step_one(false).0, 5); // 0x0200 RET to 0x010B (odd return)
    assert_eq!(sim.step_one(false).0, 1); // 0x010B NOP
    assert_eq!(sim.step_one(false).0, 3); // 0x010C MOV DPTR
    assert_eq!(sim.step_one(false).0, 1); // 0x010F CLR A
    assert_eq!(sim.step_one(false).0, 5); // 0x0110 MOVC (even pc, even tbl)
    assert_eq!(sim.cpu.acc, 0x77);
}
