use sim559::cpu::ResetKind;
use sim559::sfr::*;
use sim559::sim::{RunConfig, Simulator};
use std::fs;

fn assert_valid_vcd_structure(vcd_text: &str) {
    let mut in_defs = true;
    let mut saw_timescale = false;
    let mut saw_dumpvars = false;
    let mut saw_end_dumpvars = false;
    let mut scope_depth = 0isize;
    let mut last_ts: Option<u64> = None;
    let mut var_count = 0usize;

    for raw_line in vcd_text.lines() {
        let line = raw_line.trim();
        if line.is_empty() {
            continue;
        }
        if line.starts_with("$timescale") {
            saw_timescale = true;
        } else if line.starts_with("$scope ") {
            scope_depth += 1;
        } else if line == "$upscope $end" {
            scope_depth -= 1;
            assert!(scope_depth >= 0, "VCD $upscope underflow");
        } else if line.starts_with("$var wire ") {
            // IEEE 1364: $var wire <size> <id> <name> $end
            let parts: Vec<&str> = line.split_whitespace().collect();
            assert_eq!(parts.len(), 6, "Malformed $var line: {line}");
            assert_eq!(parts[5], "$end", "Missing $end on $var line: {line}");
            let width: u8 = parts[2]
                .parse()
                .unwrap_or_else(|_| panic!("$var width must be integer, got '{}' in: {line}", parts[2]));
            assert!(width >= 1, "Invalid $var width 0 in: {line}");
            if width > 1 {
                assert!(
                    parts[4].ends_with(&format!("[{}:0]", width - 1)),
                    "Multi-bit $var name '{}' missing bit slice in: {line}",
                    parts[4]
                );
            }
            var_count += 1;
        } else if line == "$enddefinitions $end" {
            assert_eq!(scope_depth, 0, "Unclosed $scope before $enddefinitions");
            in_defs = false;
        } else if line == "$dumpvars" {
            saw_dumpvars = true;
        } else if line == "$end" && saw_dumpvars && !saw_end_dumpvars {
            saw_end_dumpvars = true;
        } else if !in_defs && line.starts_with('#') {
            let ts: u64 = line[1..]
                .parse()
                .unwrap_or_else(|_| panic!("Invalid VCD timestamp: {line}"));
            if let Some(prev) = last_ts {
                assert!(ts >= prev, "VCD timestamp went backwards: {prev} -> {ts}");
            }
            last_ts = Some(ts);
        }
    }

    assert!(saw_timescale, "Missing $timescale");
    assert!(!in_defs, "Missing $enddefinitions");
    assert!(var_count > 0, "No $var declarations found");
    assert!(saw_dumpvars && saw_end_dumpvars, "Incomplete $dumpvars section");
}

#[test]
fn test_vcd_output_and_stimulus_playback() {
    let vcd_path = std::env::temp_dir().join("sim559_vcd_stim_test.vcd");
    let _ = fs::remove_file(&vcd_path);

    let mut sim = Simulator::new();
    // Firmware: configure P1.0 as output, copy P3.2 to P1.0 in a tight loop
    let code = [0x75, P1_DIR, 0x01, 0xA2, 0xB2, 0x92, 0x90, 0x80, 0xFA];
    sim.load_binary(&code, 0, true);

    let stim = r#"{
      "events": [
        { "time_us": 5.0, "type": "set_pin", "port": 3, "pin": 2, "state": "low" },
        { "time_us": 10.0, "type": "set_pin", "port": 3, "pin": 2, "state": "high" },
        { "time_us": 12.0, "type": "set_adc", "channel": 1, "mv": 3300 }
      ]
    }"#;
    let added = sim.load_stimulus_json(stim, true).unwrap();
    assert_eq!(added, 3);

    sim.start_vcd(Some(vcd_path.clone()), Some(&["gpio".into(), "sys".into()]))
        .unwrap();
    sim.run(RunConfig {
        duration_us: Some(20.0),
        stop_on_halt: false,
        ..Default::default()
    });

    // Mid-session PowerOn reset must keep VCD timestamps monotonically non-decreasing
    sim.reset(ResetKind::PowerOn);
    sim.run(RunConfig {
        duration_us: Some(5.0),
        stop_on_halt: false,
        ..Default::default()
    });
    sim.vcd.stop().unwrap();

    assert_eq!(sim.stimulus.pending_count(), 0);
    assert_eq!(sim.peripherals.adc.channels_raw[1], 2047);

    let vcd_text = fs::read_to_string(&vcd_path).unwrap();
    assert_valid_vcd_structure(&vcd_text);
    assert!(vcd_text.contains("pc[15:0]"));
    assert!(vcd_text.contains("p1_0"));
    assert!(vcd_text.contains("p3_2"));

    let p1_0_vals: Vec<&str> = sim
        .vcd
        .transitions
        .iter()
        .filter(|t| t.signal == "gpio.p1.p1_0")
        .map(|t| t.value.as_str())
        .collect();
    assert!(p1_0_vals.contains(&"0"), "expected p1_0 to go low: {p1_0_vals:?}");
    assert!(p1_0_vals.contains(&"1"), "expected p1_0 to go high: {p1_0_vals:?}");

    let _ = fs::remove_file(&vcd_path);
}

#[test]
fn test_chlib_delay_u8us_48mhz_exact_48_cycles() {
    let run_iterations = |iters: u8| -> u64 {
        let mut sim = Simulator::new();
        // Configure Fsys = 48 MHz (SAFE_MOD=0x55/0xAA, CLOCK_CFG=0x86, PLL_CFG=0xD8, SAFE_MOD=0)
        // followed by chlib::delayU8us with R7 = iters
        let mut code = vec![
            0x75, SAFE_MOD, 0x55,
            0x75, SAFE_MOD, 0xAA,
            0x75, CLOCK_CFG, 0x86,
            0x75, PLL_CFG, 0xD8,
            0x75, SAFE_MOD, 0x00,
            0x7F, iters,       // MOV R7, #iters
            0x02, 0x01, 0x00,  // LJMP 0x0100
        ];
        sim.load_binary(&code, 0x0000, true);
        code.clear();

        // delayU8us aligned at 0x0100 (even):
        //   0x0100: MOV A, #8   (74 08)
        //   0x0102: DEC A       (14)       <-- loop2$ (even)
        //   0x0103: JNZ 0x0102  (70 FD)
        //   0x0105: NOP; NOP    (00 00)
        //   0x0107: DEC R7      (1F)
        //   0x0108: MOV A, R7   (EF)
        //   0x0109: JNZ 0x0100  (70 F5)
        //   0x010B: SJMP $      (80 FE)
        sim.memory.code[0x0100..0x010D].copy_from_slice(&[
            0x74, 0x08, 0x14, 0x70, 0xFD, 0x00, 0x00, 0x1F, 0xEF, 0x70, 0xF5, 0x80, 0xFE,
        ]);

        // Advance until entry at PC == 0x0100
        while sim.cpu.pc != 0x0100 {
            sim.step_one(false);
        }
        let c_start = sim.cpu.cycles;
        // Run until loop completes (PC reaches 0x010B)
        while sim.cpu.pc != 0x010B {
            sim.step_one(false);
        }
        sim.cpu.cycles - c_start
    };

    let c10 = run_iterations(10);
    let c20 = run_iterations(20);
    // Each outer iteration is 2 + ((1+4)*7 + (1+2)) + 1+1+1+1+4 = 48 cycles (= 1.000 us @ 48 MHz)
    // Last iteration exits via not-taken JNZ (2T instead of 4T), so N*48 - 2.
    assert_eq!(c10, 10 * 48 - 2);
    assert_eq!(c20 - c10, 10 * 48);
}

#[test]
fn test_iona_us_data_write_3m_vcd_waveform() {
    let run_3m_at_start = |start_addr: u16| -> Vec<(u64, String)> {
        let mut sim = Simulator::new();
        // Configure 48 MHz, P4_DIR = 0x03, P4_OUT = 0x01 (idle HIGH), R1 = 1, R2 = 2,
        // DPL = 0x55 (LSB-first: 1,0,1,0,1,0,1,0 => every bit toggles), R7 = 8, then LJMP start_addr
        let mut boot = vec![
            0x75, SAFE_MOD, 0x55,
            0x75, SAFE_MOD, 0xAA,
            0x75, CLOCK_CFG, 0x86,
            0x75, PLL_CFG, 0xD8,
            0x75, SAFE_MOD, 0x00,
            0x75, P4_DIR, 0x03,
            0x75, P4_OUT, 0x01,
            0x79, 0x01,       // MOV R1, #0x01
            0x7A, 0x02,       // MOV R2, #0x02
            0x75, DPL, 0x55,  // MOV DPL, #0x55
            0x02, (start_addr >> 8) as u8, (start_addr & 0xFF) as u8,
        ];
        sim.load_binary(&boot, 0x0000, true);
        boot.clear();

        // Exact iona-us data_write_3M machine sequence:
        let asm_3m = [
            0x8A, P4_OUT,             // +0:  MOV P4_OUT, R2 (start bit -> 0)
            0x79, 0x01,               // +2:  MOV R1, #0x01
            0x7A, 0x02,               // +4:  MOV R2, #0x02
            0xE5, DPL,                // +6:  MOV A, DPL
            0x7F, 0x08,               // +8:  MOV R7, #0x08
            // _3m_loop (+10):
            0x13,                     // +10: RRC A
            0x40, 0x0C,               // +11: JC _3m_send_1 (+25)
            // _3m_send_0 (+13):
            0x00, 0x00,               // +13: NOP; NOP
            0x8A, P4_OUT,             // +15: MOV P4_OUT, R2
            0x00, 0x00, 0x00, 0x00,   // +17: 4x NOP
            0xDF, 0xF3,               // +21: DJNZ R7, _3m_loop (+10)
            0x80, 0x0A,               // +23: SJMP _3m_stop (+35)
            // _3m_send_1 (+25):
            0x89, P4_OUT,             // +25: MOV P4_OUT, R1
            0x00, 0x00, 0x00, 0x00,   // +27: 4x NOP
            0xDF, 0xE9,               // +31: DJNZ R7, _3m_loop (+10)
            0x80, 0x00,               // +33: SJMP _3m_stop (+35)
            // _3m_stop (+35):
            0x00, 0x00, 0x00,         // +35: 3x NOP
            0x89, P4_OUT,             // +38: MOV P4_OUT, R1 (stop bit -> 1)
            0x80, 0xFE,               // +40: SJMP $
        ];
        sim.memory.code[start_addr as usize..start_addr as usize + asm_3m.len()]
            .copy_from_slice(&asm_3m);

        while sim.cpu.pc != start_addr {
            sim.step_one(false);
        }
        // Start VCD (in-memory) right as data_write_3M begins
        sim.start_vcd(None, Some(&["gpio".into()])).unwrap();
        let t0 = sim.time_ns();
        sim.run(RunConfig {
            max_cycles: Some(200),
            stop_on_halt: true,
            ..Default::default()
        });

        sim.vcd
            .transitions
            .iter()
            .filter(|t| t.signal == "gpio.p4.p4_0")
            .map(|t| (t.time_ns - t0, t.value.clone()))
            .collect()
    };

    // Case 1: odd start (0x0121) -> _3m_loop odd, _3m_send_1 even, both djnz even->odd (5T), jc->even (4T)
    // All 8 data bits bit0..bit7 have 333..=334 ns bit cells (= 16 cycles @ 48 MHz = 3.000 Mbps)
    let odd_edges = run_3m_at_start(0x0121);
    assert_eq!(odd_edges.len(), 11); // initial "1", start "0", 8 alternating data bits, stop "1"
    let odd_deltas: Vec<u64> = odd_edges[2..10]
        .windows(2)
        .map(|w| w[1].0 - w[0].0)
        .collect();
    assert!(
        odd_deltas.iter().all(|&d| (333..=334).contains(&d)),
        "expected exact 16-cycle (333-334 ns) bit periods at odd alignment, got {odd_deltas:?}"
    );
    // Total span of 7 data transitions = 7 * 16 = 112 cycles = 2333 ns @ 48 MHz
    let total_7bits_ns = odd_edges[9].0 - odd_edges[2].0;
    assert!(
        (2333..=2334).contains(&total_7bits_ns),
        "expected 112 cycles (~2333 ns) across 7 bit periods, got {total_7bits_ns} ns"
    );

    // Case 2: even start (0x0120) -> _3m_send_1 is odd, so `jc _3m_send_1` gains +1T odd penalty (17 cycles ~= 354 ns)
    let even_edges = run_3m_at_start(0x0120);
    let even_deltas: Vec<u64> = even_edges[2..10]
        .windows(2)
        .map(|w| w[1].0 - w[0].0)
        .collect();
    assert!(
        even_deltas.iter().any(|&d| (354..=355).contains(&d)),
        "expected +1T odd-target branch penalty (~354 ns) on 0->1 transitions at even start, got {even_deltas:?}"
    );
}
