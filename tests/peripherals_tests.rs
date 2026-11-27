use sim559::peripherals::gpio::{LogicLevel, PinDrive};
use sim559::peripherals::usb::UsbToken;
use sim559::sfr::*;
use sim559::sim::{RunConfig, Simulator, StopReason};

#[test]
fn test_uart0_tx_and_rx() {
    let mut sim = Simulator::new();
    // Configure 48MHz, Timer1 mode 2 115200 baud, send "Hi", wait for RI and echo byte + 1.
    // 0000:
    //   SAFE_MOD=0x55, 0xAA, CLOCK_CFG=0x86, PLL_CFG=0xD8, SAFE_MOD=0
    //   SCON=0x50 (mode 1, REN=1)
    //   TMOD=0x20, T2MOD=0xA0 (bTMR_CLK|bT1_CLK), PCON|=0x80 (SMOD), TH1=230, TR1=1
    //   SBUF='H'; JNB TI, $; CLR TI
    //   SBUF='i'; JNB TI, $; CLR TI
    //   JNB RI, $; CLR RI; MOV A, SBUF; INC A; MOV SBUF, A; JNB TI, $; SJMP $
    let code = [
        0x75, 0xA1, 0x55, // MOV SAFE_MOD, #0x55
        0x75, 0xA1, 0xAA, // MOV SAFE_MOD, #0xAA
        0x75, 0xB3, 0x86, // MOV CLOCK_CFG, #0x86
        0x75, 0xB2, 0xD8, // MOV PLL_CFG, #0xD8
        0x75, 0xA1, 0x00, // MOV SAFE_MOD, #0x00
        0x75, 0x98, 0x50, // MOV SCON, #0x50
        0x75, 0x89, 0x20, // MOV TMOD, #0x20
        0x75, 0xC9, 0xA0, // MOV T2MOD, #0xA0
        0x43, 0x87, 0x80, // ORL PCON, #0x80
        0x75, 0x8D, 230,  // MOV TH1, #230
        0xD2, 0x8E,       // SETB TR1
        0x75, 0x99, b'H', // MOV SBUF, #'H'
        0x30, 0x99, 0xFD, // JNB TI, $
        0xC2, 0x99,       // CLR TI
        0x75, 0x99, b'i', // MOV SBUF, #'i'
        0x30, 0x99, 0xFD, // JNB TI, $
        0xC2, 0x99,       // CLR TI
        0x30, 0x98, 0xFD, // JNB RI, $
        0xC2, 0x98,       // CLR RI
        0xE5, 0x99,       // MOV A, SBUF
        0x04,             // INC A
        0xF5, 0x99,       // MOV SBUF, A
        0x30, 0x99, 0xFD, // JNB TI, $
        0x80, 0xFE,       // SJMP $
    ];
    sim.load_binary(&code, 0, true);
    sim.peripherals.uart0.inject_rx(b"A");

    let out = sim.run(RunConfig {
        max_cycles: Some(50_000),
        stop_on_halt: true,
        ..Default::default()
    });
    assert!(matches!(out.stop_reason, StopReason::HaltLoop { .. }));
    assert_eq!(sim.peripherals.uart0.tx_log, b"HiB");
}

#[test]
fn test_uart1_loopback_and_fifo() {
    let mut sim = Simulator::new();
    // Enable UART1 FIFO, loopback, send 0x5A, wait for LSR.0, read SER1_FIFO into A
    let code = [
        0x75, SER1_LCR, 0x80, // DLAB=1
        0x75, SER1_DIV, 0x01,
        0x75, SER1_DLL, 0x01,
        0x75, SER1_DLM, 0x00,
        0x75, SER1_LCR, 0x03, // 8N1, DLAB=0
        0x75, SER1_FCR, 0x01, // FIFO enable
        0x75, SER1_MCR, 0x10, // Loopback
        0x75, SER1_FIFO, 0x5A,
        0xE5, SER1_LSR,       // loop: MOV A, SER1_LSR
        0x30, 0xE0, 0xFB,     // JNB ACC.0, loop
        0xE5, SER1_FIFO,      // MOV A, SER1_FIFO
        0x80, 0xFE,           // SJMP $
    ];
    sim.load_binary(&code, 0, true);
    let out = sim.run(RunConfig {
        max_cycles: Some(2000),
        stop_on_halt: true,
        ..Default::default()
    });
    assert!(matches!(out.stop_reason, StopReason::HaltLoop { .. }));
    assert_eq!(sim.cpu.acc, 0x5A);
}

#[test]
fn test_spi0_master_and_loopback() {
    let mut sim = Simulator::new();
    sim.peripherals.spi0.loopback = true;
    // Configure SPI0 master, CK_SE=2, write 0xAB to SPI0_DATA, wait S0_FREE, read SPI0_DATA
    let code = [
        0x75, SPI0_CK_SE, 0x02,
        0x75, SPI0_CTRL, 0x61, // MOSI_OE | SCK_OE | AUTO_IF
        0x75, SPI0_DATA, 0xAB,
        0x30, 0xFB, 0xFD,      // JNB S0_FREE (0xF8.3), $
        0xE5, SPI0_DATA,       // MOV A, SPI0_DATA
        0x80, 0xFE,
    ];
    sim.load_binary(&code, 0, true);
    let out = sim.run(RunConfig {
        max_cycles: Some(500),
        stop_on_halt: true,
        ..Default::default()
    });
    assert!(matches!(out.stop_reason, StopReason::HaltLoop { .. }));
    assert_eq!(sim.cpu.acc, 0xAB);
    assert_eq!(sim.peripherals.spi0.tx_log, vec![0xAB]);
}

#[test]
fn test_adc_manual_sampling() {
    let mut sim = Simulator::new();
    sim.peripherals.adc.set_channel_mv(2, 1650); // ~1023
    let code = [
        0x75, ADC_SETUP, 0x04, // bADC_POWER_EN
        0x75, ADC_EX_SW, 0x04, // 11-bit
        0x75, ADC_CHANN, 0x04, // channel 2 (1<<2)
        0x75, ADC_CTRL, 0x80,  // bADC_SAMPLE=1
        0x75, ADC_CTRL, 0x00,  // bADC_SAMPLE=0 -> completes conversion
        0xE5, ADC_FIFO_L,      // MOV A, ADC_FIFO_L -> R0
        0xF8,
        0xE5, ADC_FIFO_H,      // MOV A, ADC_FIFO_H -> R1
        0xF9,
        0x80, 0xFE,
    ];
    sim.load_binary(&code, 0, true);
    let out = sim.run(RunConfig {
        max_cycles: Some(200),
        stop_on_halt: true,
        ..Default::default()
    });
    assert!(matches!(out.stop_reason, StopReason::HaltLoop { .. }));
    let val = u16::from_le_bytes([sim.memory.read_iram(0), sim.memory.read_iram(1)]);
    assert!((1020..=1025).contains(&val), "unexpected ADC val: {val}");
}

#[test]
fn test_flash_erase_and_program() {
    let mut sim = Simulator::new();
    // Unlock safe mode -> GLOBAL_CFG |= bDATA_WE -> erase 0xF000 -> program 0x1234 at 0xF000
    let code = [
        0x75, SAFE_MOD, 0x55,
        0x75, SAFE_MOD, 0xAA,
        0x75, GLOBAL_CFG, B_DATA_WE,
        0x75, SAFE_MOD, 0x00,
        0x75, ROM_ADDR_L, 0x00,
        0x75, ROM_ADDR_H, 0xF0,
        0x75, ROM_CTRL, ROM_CMD_ERASE,
        0xAF, ROM_STATUS,       // MOV R7, ROM_STATUS (expect 0xC0)
        0x75, ROM_DATA_L, 0x34,
        0x75, ROM_DATA_H, 0x12,
        0x75, ROM_CTRL, ROM_CMD_PROG,
        0xAE, ROM_STATUS,       // MOV R6, ROM_STATUS (expect 0xC0)
        0x80, 0xFE,
    ];
    sim.load_binary(&code, 0, true);
    let out = sim.run(RunConfig {
        max_cycles: Some(200),
        stop_on_halt: true,
        ..Default::default()
    });
    assert!(matches!(out.stop_reason, StopReason::HaltLoop { .. }));
    assert_eq!(sim.memory.read_iram(7), 0xC0);
    assert_eq!(sim.memory.read_iram(6), 0xC0);
    assert_eq!(sim.memory.read_code(0xF000), 0x34);
    assert_eq!(sim.memory.read_code(0xF001), 0x12);
}

#[test]
fn test_pwm1_and_gpio_pin_resolution() {
    let mut sim = Simulator::new();
    // Route PWM1 to P4.3 (PIN_FUNC |= 0x80), cycle=4, duty=2
    let code = [
        0x75, PIN_FUNC, B_PWM1_PIN_X,
        0x75, P4_DIR, 0x08,
        0x75, PWM_CK_SE, 0x01,
        0x75, PWM_CYCLE, 0x04,
        0x75, PWM_DATA, 0x02,
        0x75, PWM_CTRL, 0x08, // bPWM_OUT_EN
        0x00,                 // NOP (1T)
        0x80, 0xFD,           // SJMP -3 (4T => 5T loop, coprime to 4-cycle PWM period)
    ];
    sim.load_binary(&code, 0, true);
    sim.run(RunConfig {
        max_cycles: Some(60),
        stop_on_halt: false,
        ..Default::default()
    });
    let mut saw_high = false;
    let mut saw_low = false;
    for _ in 0..10 {
        sim.step_one(false);
        match sim.peripherals.gpio.resolve_pin(4, 3) {
            LogicLevel::High => saw_high = true,
            LogicLevel::Low => saw_low = true,
            _ => {}
        }
    }
    assert!(saw_high && saw_low, "PWM1 did not toggle on P4.3");

    sim.peripherals.gpio.set_external(5, 7, PinDrive::High);
    assert_eq!(sim.peripherals.gpio.resolve_pin(5, 7), LogicLevel::High);
}

#[test]
fn test_usb_device_and_host_dma() {
    let mut sim = Simulator::new();
    // Test USB Device mode: set UEP0_DMA = 0x0100 (big-endian: 0x2448=0x01, 0x2449=0x00)
    // UEP0_CTRL = UEP_R_RES_ACK | UEP_T_RES_ACK (0x00), UEP0_T_LEN = 2
    sim.peripherals.write_xdata(0x2448, 0x01, &mut sim.memory);
    sim.peripherals.write_xdata(0x2449, 0x00, &mut sim.memory);
    sim.memory.xram[0x0100] = 0x12;
    sim.memory.xram[0x0101] = 0x01;
    sim.peripherals.usb.ep_ctrl[0] = 0x00;
    sim.peripherals.usb.ep_t_len[0] = 2;

    let setup_pkt = [0x80, 0x06, 0x00, 0x01, 0x00, 0x00, 0x12, 0x00];
    let res = sim.peripherals.usb.device_transfer(
        10,
        UsbToken::Setup,
        0,
        &setup_pkt,
        &mut sim.memory.xram,
    );
    assert_eq!(res.handshake, "ACK");
    assert_eq!(&sim.memory.xram[0x0100..0x0108], &setup_pkt);
    assert_eq!(sim.peripherals.usb.int_fg & 0x02, 0x02);

    // Put descriptor in EP0 buffer and test IN transfer
    sim.memory.xram[0x0100] = 0x12;
    sim.memory.xram[0x0101] = 0x01;
    sim.peripherals.usb.ep_t_len[0] = 2;
    let in_res = sim.peripherals.usb.device_transfer(
        20,
        UsbToken::In,
        0,
        &[],
        &mut sim.memory.xram,
    );
    assert_eq!(in_res.handshake, "ACK");
    assert_eq!(in_res.tx_data, vec![0x12, 0x01]);

    // Test USB Host mode: UH_RX_DMA = 0x0200, UH_TX_DMA = 0x0300
    sim.peripherals.usb.reset();
    sim.peripherals.usb.ctrl = 0x81; // bUC_HOST_MODE | bUC_DMA_EN
    sim.peripherals.write_xdata(0x244C, 0x02, &mut sim.memory);
    sim.peripherals.write_xdata(0x244D, 0x00, &mut sim.memory);
    sim.peripherals.write_xdata(0x244E, 0x03, &mut sim.memory);
    sim.peripherals.write_xdata(0x244F, 0x00, &mut sim.memory);
    sim.peripherals.usb.queue_host_response(0x02, vec![0xDE, 0xAD, 0xBE, 0xEF]);
    sim.peripherals.usb.write_sfr(UEP2_T_LEN, 0x90); // IN EP0 (UH_EP_PID)
    assert_eq!(sim.peripherals.usb.int_fg & 0x02, 0); // not ready yet
    sim.peripherals.usb.tick(64, 48_000_000, 100, &mut sim.memory.xram);
    assert_eq!(sim.peripherals.usb.int_fg & 0x02, 0x02);
    assert_eq!(sim.peripherals.usb.rx_len, 4);
    assert_eq!(&sim.memory.xram[0x0200..0x0204], &[0xDE, 0xAD, 0xBE, 0xEF]);
}

#[test]
fn test_gpio_ie_interrupt_and_rxd1_mux() {
    use sim559::cpu::ResetKind;
    let mut sim = Simulator::new();
    // Vector 0x0063 (INT_NO_GPIO = 12): INC R0; RETI
    // 0x0100: enable GPIO_IE edge mode on P1.4 (0x90) and RXD1 on P4.0 (SER1_IER = 0x10, GPIO_IE |= 0x40)
    //         IE_EX |= 0x40 (IE_GPIO), EA = 1
    sim.load_binary(&[0x02, 0x01, 0x00], 0x0000, true);
    sim.memory.code[0x0063..0x0065].copy_from_slice(&[0x08, 0x32]); // INC R0; RETI
    let main_prog = [
        0x75, SER1_IER, 0x10, // UART1 pin_mod=1 => RXD1 on P4.0
        0x75, GPIO_IE, 0xD0,  // bIE_IO_EDGE | bIE_RXD1_LO | bIE_P1_4_LO
        0x75, IE_EX, 0x40,    // IE_GPIO
        0xD2, 0xAF,           // SETB EA
        0x80, 0xFE,           // SJMP $
    ];
    sim.memory.code[0x0100..0x0100 + main_prog.len()].copy_from_slice(&main_prog);
    sim.reset(ResetKind::PowerOn);

    // Run until halt loop
    sim.run(RunConfig {
        max_instructions: Some(15),
        stop_on_halt: true,
        ..Default::default()
    });
    assert_eq!(sim.memory.read_iram(0), 0);

    // Drive P1.4 low -> triggers GPIO ISR once
    sim.peripherals.gpio.set_external(1, 4, PinDrive::Low);
    sim.run(RunConfig {
        max_instructions: Some(15),
        stop_on_halt: false,
        ..Default::default()
    });
    assert_eq!(sim.memory.read_iram(0), 1);

    // Drive P4.0 (remapped RXD1) low -> triggers GPIO ISR a second time
    sim.peripherals.gpio.set_external(4, 0, PinDrive::Low);
    sim.run(RunConfig {
        max_instructions: Some(15),
        stop_on_halt: false,
        ..Default::default()
    });
    assert_eq!(sim.memory.read_iram(0), 2);
}

#[test]
fn test_timer3_capture_and_irq_and_watchdog() {
    use sim559::cpu::ResetKind;
    let mut sim = Simulator::new();
    // Vector 0x003B (INT_NO_TMR3 = 7): INC R0; ORL T3_STAT, #0x10; RETI
    // Vector 0x006B (INT_NO_WDOG = 13): INC R1; RETI
    sim.load_binary(&[0x02, 0x01, 0x00], 0x0000, true);
    sim.memory.code[0x003B..0x0041].copy_from_slice(&[0x08, 0x43, T3_STAT, 0x10, 0x32, 0x00]);
    sim.memory.code[0x006B..0x006E].copy_from_slice(&[0x09, 0x32, 0x00]);

    // Configure Timer3 capture mode on P1.2 (falling edge: cap_mode=2 => 0x80), CK_SE = 3000 (0x0BB8)
    // T3_SETUP = bT3_EN_CK_SE -> write 0x0BB8 -> T3_SETUP = bT3_IE_ACT (0x10)
    // T3_CTRL = 0x85 (cap falling | CNT_EN | MOD_CAP)
    let main_prog = [
        0x75, T3_SETUP, 0x01,
        0x75, T3_CK_SE_L, 0xB8,
        0x75, T3_CK_SE_H, 0x0B,
        0x75, T3_SETUP, 0x10, // bT3_IE_ACT
        0x75, T3_END_L, 0xFF,
        0x75, T3_END_H, 0xFF,
        0x75, T3_CTRL, 0x85,  // cap falling + CNT_EN + MOD_CAP
        0x75, IE_EX, 0x82,    // IE_WDOG | IE_TMR3
        0xD2, 0xAF,           // SETB EA
        0x80, 0xFE,           // SJMP $
    ];
    sim.memory.code[0x0100..0x0100 + main_prog.len()].copy_from_slice(&main_prog);
    sim.reset(ResetKind::PowerOn);

    // Run until halt loop
    sim.run(RunConfig {
        max_instructions: Some(25),
        stop_on_halt: true,
        ..Default::default()
    });

    // Advance 3500 cycles so T3_COUNT increments once (> 3000)
    sim.run(RunConfig {
        max_cycles: Some(3500),
        stop_on_halt: false,
        ..Default::default()
    });
    assert_eq!(sim.memory.read_iram(0), 0);

    // Falling edge on P1.2 (CAP3) MUST be captured even though T3_CK_SE = 3000!
    sim.peripherals.gpio.set_external(1, 2, PinDrive::Low);
    sim.run(RunConfig {
        max_instructions: Some(10),
        stop_on_halt: false,
        ..Default::default()
    });
    assert_eq!(sim.memory.read_iram(0), 1);
    assert_eq!(sim.peripherals.timers.t3_fifo.len(), 1);
    assert_eq!(sim.peripherals.timers.t3_fifo[0], 1);

    // Test Watchdog interrupt (WDOG_COUNT = 0xFF -> overflows after 262144 cycles)
    sim.peripherals.wdog.count = 0xFF;
    sim.run(RunConfig {
        max_cycles: Some(262_200),
        stop_on_halt: false,
        ..Default::default()
    });
    assert_eq!(sim.memory.read_iram(1), 1);
}

#[test]
fn test_uart0_timer2_baud_xbus_aux_and_uart1_fifo_trigger() {
    let mut sim = Simulator::new();
    // UART0 Mode 1 with Timer2 TCLK=1 (T2CON = 0x14, RCAP2 = 0xFFFE => 2 T2 ticks * 16 = 32 T2 ticks = 128 cycles/bit)
    // Send 'Z', read XBUS_AUX right after MOV SBUF, #'Z' -> bit 7 (B_UART0_TX) must be 1!
    // Then wait for TI and verify cycles elapsed >= 1000 (16x baud divisor, not 1x!).
    let code = [
        0x75, SCON, 0x40,   // Mode 1
        0x75, RCAP2L, 0xFE,
        0x75, RCAP2H, 0xFF,
        0x75, TL2, 0xFE,
        0x75, TH2, 0xFF,
        0x75, T2CON, 0x14,  // TCLK=1 | TR2=1
        0x75, SBUF, b'Z',
        0xE5, XBUS_AUX,     // MOV A, XBUS_AUX -> R0
        0xF8,
        0x30, 0x99, 0xFD,   // JNB TI, $
        0x80, 0xFE,
    ];
    sim.load_binary(&code, 0, true);
    let out = sim.run(RunConfig {
        max_cycles: Some(5000),
        stop_on_halt: true,
        ..Default::default()
    });
    assert!(matches!(out.stop_reason, StopReason::HaltLoop { .. }));
    assert_eq!(sim.memory.read_iram(0) & B_UART0_TX, B_UART0_TX);
    assert_eq!(sim.peripherals.uart0.tx_log, b"Z");
    assert!(out.total_cycles >= 1200, "expected 16x Timer2 baud timing, got {} cycles", out.total_cycles);

    // UART1 FIFO trigger level = 4 bytes (FCR = 0x81, IER = 0x01)
    sim.peripherals.uart1.reset();
    sim.peripherals.uart1.write_sfr(SER1_FCR, 0x81);
    sim.peripherals.uart1.write_sfr(SER1_IER, 0x01);
    sim.peripherals.uart1.rx_fifo.push_back(1);
    sim.peripherals.uart1.rx_fifo.push_back(2);
    assert_eq!(sim.peripherals.uart1.iir() & 0x0F, 0x01); // not yet at trigger 4
    sim.peripherals.uart1.rx_fifo.push_back(3);
    sim.peripherals.uart1.rx_fifo.push_back(4);
    assert_eq!(sim.peripherals.uart1.iir() & 0x0F, 0x04); // U1_INT_RECV_RDY
}

#[test]
fn test_usb_sie_status_int_busy_ep_mux_and_spi_miso_init() {
    use sim559::peripherals::gpio::Gpio;

    let mut sim = Simulator::new();
    // 1. U_SIE_FREE mirrored into USB_INT_FG when idle
    assert_eq!(sim.peripherals.usb.read_sfr(USB_INT_FG).unwrap() & 0x20, 0x20);

    // 2. bUC_INT_BUSY auto-NAK while UIF_TRANSFER is still set
    sim.peripherals.usb.write_sfr(USB_CTRL, 0x08); // bUC_INT_BUSY
    sim.memory.xram[0x0100] = 0x99;
    sim.peripherals.usb.write_xsfr(0x2448, 0x01); // UEP0_DMA_H = 0x01 -> 0x0100
    sim.peripherals.usb.write_xsfr(0x2449, 0x00);
    let ok = sim.peripherals.usb.device_transfer(
        10,
        UsbToken::Setup,
        0,
        &[0x80, 0x06, 0x00, 0x01],
        &mut sim.memory.xram,
    );
    assert_eq!(ok.handshake, "ACK");
    assert_eq!(sim.memory.xram[0x0100], 0x80);
    let busy_nak = sim.peripherals.usb.device_transfer(
        20,
        UsbToken::Out,
        0,
        &[0x11, 0x22],
        &mut sim.memory.xram,
    );
    assert_eq!(busy_nak.handshake, "NAK");
    assert_eq!(sim.memory.xram[0x0100], 0x80); // untouched
    assert_ne!(sim.peripherals.usb.read_sfr(USB_INT_FG).unwrap() & 0x80, 0);
    assert_ne!(sim.peripherals.usb.read_sfr(USB_INT_ST).unwrap() & 0x80, 0);
    // Clear UIF_TRANSFER then next ACK clears U_IS_NAK
    sim.peripherals.usb.write_sfr(USB_INT_FG, 0x02);
    let ok2 = sim
        .peripherals
        .usb
        .device_transfer(30, UsbToken::Out, 0, &[0x44], &mut sim.memory.xram);
    assert_eq!(ok2.handshake, "ACK");
    assert_eq!(sim.peripherals.usb.read_sfr(USB_INT_FG).unwrap() & 0x80, 0);
    sim.peripherals.usb.write_sfr(USB_INT_FG, 0x02);
    sim.peripherals.usb.write_sfr(USB_CTRL, 0x00); // disable bUC_INT_BUSY for EP gating test

    // 3. EP1..4 enable gating via UEP4_1_MOD / UEP2_3_MOD
    let disabled =
        sim.peripherals
            .usb
            .device_transfer(40, UsbToken::In, 1, &[], &mut sim.memory.xram);
    assert_eq!(disabled.handshake, "TIMEOUT");
    sim.peripherals.usb.write_xsfr(0x2446, 0x40); // bUEP1_TX_EN only
    let tx_ok = sim
        .peripherals
        .usb
        .device_transfer(50, UsbToken::In, 1, &[], &mut sim.memory.xram);
    assert_eq!(tx_ok.handshake, "ACK");
    let rx_disabled =
        sim.peripherals
            .usb
            .device_transfer(60, UsbToken::Out, 1, &[0xAA], &mut sim.memory.xram);
    assert_eq!(rx_disabled.handshake, "TIMEOUT");

    // 4. USB_HUB_ST live pin bits and bUMS_BUS_RESET clearing
    let mut gpio = Gpio::new();
    sim.peripherals.usb.host_set_attach(70, 0, true, false, &mut gpio);
    assert_eq!(sim.peripherals.usb.hub_st & 0x0F, 0x0A); // H0_ATTACH | DP_PIN
    sim.peripherals.usb.host_set_attach(80, 1, true, true, &mut gpio);
    assert_eq!(sim.peripherals.usb.hub_st & 0xF0, 0xD0); // H1_ATTACH | HM_LEVEL | HM_PIN
    sim.peripherals.usb.trigger_bus_reset(85);
    assert_ne!(sim.peripherals.usb.mis_st & 0x08, 0);
    sim.peripherals.usb.write_sfr(USB_INT_FG, 0x01);
    assert_eq!(sim.peripherals.usb.mis_st & 0x08, 0);

    // 5. SPI0 & SPI1 MISO bit-0 immediate initialization
    sim.peripherals.spi0.reset();
    sim.peripherals.spi0.rx_queue.push_back(0x80); // MSB = 1
    sim.peripherals.spi0.start_transfer(0x00);
    assert!(sim.peripherals.spi0.miso_state);
    sim.peripherals.spi0.setup = 0x08; // LSB first
    sim.peripherals.spi0.rx_queue.push_back(0x01); // LSB = 1
    sim.peripherals.spi0.start_transfer(0x00);
    assert!(sim.peripherals.spi0.miso_state);
    sim.peripherals.spi1.reset();
    sim.peripherals.spi1.rx_queue.push_back(0x80);
    sim.peripherals.spi1.start_transfer(0x00);
    assert!(sim.peripherals.spi1.miso_state);
}
