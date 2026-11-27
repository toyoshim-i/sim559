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
