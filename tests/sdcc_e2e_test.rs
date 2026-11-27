use sim559::loader::FirmwareFormat;
use sim559::sim::{RunConfig, Simulator, StopReason};
use std::fs;
use std::process::Command;

#[test]
fn test_sdcc_compiled_ch559_firmware_e2e() {
    let tmp = std::env::temp_dir().join("sim559_sdcc_e2e");
    let _ = fs::create_dir_all(&tmp);
    let c_path = tmp.join("fw.c");
    let ihx_path = tmp.join("fw.ihx");
    let vcd_path = tmp.join("fw.vcd");

    let c_src = r#"
#include <compiler.h>
#include <stdint.h>

SFR(P0, 0x80);
SFR(P1, 0x90);
SFR(P3, 0xB0);
SFR(P4_OUT, 0xC0);
SFR(P0_DIR, 0xC4);
SFR(P1_DIR, 0xBA);
SFR(P4_DIR, 0xC2);
SFR(PIN_FUNC, 0xCE);
SFR(SAFE_MOD, 0xA1);
SFR(CLOCK_CFG, 0xB3);
SFR(PLL_CFG, 0xB2);
SFR(TMOD, 0x89);
SFR(TH1, 0x8D);
SFR(T2MOD, 0xC9);
SFR(PCON, 0x87);
SFR(SCON, 0x98);
SFR(SBUF, 0x99);
SFR(PWM_DATA, 0x9C);
SFR(PWM_CTRL, 0x9D);
SFR(PWM_CK_SE, 0x9E);
SFR(PWM_CYCLE, 0x9F);

SBIT(TR1, 0x88, 6);
SBIT(TI, 0x98, 1);
SBIT(SM1, 0x98, 6);
SBIT(P1_0, 0x90, 0);
SBIT(P3_2, 0xB0, 2);

static void uart0_putc(char c) {
    while (!TI);
    TI = 0;
    SBUF = (uint8_t)c;
}

void main(void) {
    SAFE_MOD = 0x55;
    SAFE_MOD = 0xAA;
    CLOCK_CFG = (CLOCK_CFG & 0xE0) | 6; // 48MHz
    PLL_CFG = 0xD8;
    SAFE_MOD = 0x00;

    P0_DIR |= 0x08;
    PIN_FUNC |= 0x10; // UART0 on P0.2/P0.3
    SCON = 0x40;      // Mode 1
    TMOD |= 0x20;
    T2MOD |= 0xA0;
    PCON |= 0x80;
    TH1 = 230;
    TR1 = 1;
    TI = 1;

    P1_DIR |= 0x01;
    P1_0 = 0;

    // PWM1 on P4.3
    PIN_FUNC |= 0x80;
    P4_DIR |= 0x08;
    PWM_CK_SE = 1;
    PWM_CYCLE = 8;
    PWM_DATA = 4;
    PWM_CTRL = 0x08;

    uart0_putc('O');
    uart0_putc('K');
    uart0_putc('\n');
    while (!TI);

    // Wait for P3.2 pulled low by stimulus, then set P1.0 = 1
    while (P3_2);
    P1_0 = 1;

    for (;;);
}
"#;
    fs::write(&c_path, c_src).unwrap();

    let status = Command::new("sdcc")
        .args([
            "-mmcs51",
            "-o",
            ihx_path.to_str().unwrap(),
            c_path.to_str().unwrap(),
        ])
        .status()
        .expect("failed to execute sdcc");
    assert!(status.success(), "sdcc compilation failed");

    let mut sim = Simulator::new();
    sim.load_firmware_file(&ihx_path, FirmwareFormat::Hex, 0, true)
        .unwrap();
    sim.load_stimulus_json(
        r#"{"events":[{"time_us":300.0,"type":"set_pin","port":3,"pin":2,"state":"low"}]}"#,
        true,
    )
    .unwrap();
    sim.start_vcd(Some(vcd_path.clone()), None).unwrap();

    let outcome = sim.run(RunConfig {
        duration_us: Some(600.0),
        stop_on_halt: true,
        ..Default::default()
    });
    sim.vcd.stop().unwrap();

    assert!(
        matches!(outcome.stop_reason, StopReason::HaltLoop { .. }),
        "unexpected stop reason: {:?}",
        outcome.stop_reason
    );
    assert_eq!(sim.cpu.fsys_hz(), 48_000_000);
    assert_eq!(sim.peripherals.uart0.tx_log, b"OK\n");
    assert_eq!(sim.peripherals.gpio.ports[1].latch & 0x01, 0x01);

    let vcd_content = fs::read_to_string(&vcd_path).unwrap();
    assert!(vcd_content.contains("$timescale 1ns $end"));
    assert!(vcd_content.contains("p1_0"));
    assert!(vcd_content.contains("p4_3"));
    assert!(vcd_content.contains("p0_3"));
    assert!(vcd_content.contains("p3_2"));

    let _ = fs::remove_dir_all(&tmp);
}
