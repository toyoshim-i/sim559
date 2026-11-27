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
