use sim559::sfr::*;
use sim559::sim::{RunConfig, Simulator};
use std::fs;

#[test]
fn test_vcd_output_and_stimulus_playback() {
    let vcd_path = std::env::temp_dir().join("sim559_vcd_stim_test.vcd");
    let _ = fs::remove_file(&vcd_path);

    let mut sim = Simulator::new();
    // Firmware: configure P1.0 as output, copy P3.2 to P1.0 in a tight loop
    // 0000: MOV P1_DIR, #0x01  (75 BA 01)
    // 0003: MOV C, P3.2        (A2 B2)
    // 0005: MOV P1.0, C        (92 90)
    // 0007: SJMP 0x0003        (80 FA)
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
    sim.vcd.stop().unwrap();

    assert_eq!(sim.stimulus.pending_count(), 0);
    assert_eq!(sim.peripherals.adc.channels_raw[1], 2047);

    let vcd_text = fs::read_to_string(&vcd_path).unwrap();
    assert!(vcd_text.contains("$timescale 1ns $end"));
    assert!(vcd_text.contains("$scope module ch559 $end"));
    assert!(vcd_text.contains("$dumpvars"));
    assert!(vcd_text.contains("p1_0"));
    assert!(vcd_text.contains("p3_2"));

    // Verify P1.0 transitioned to 0 and back to 1 in buffered transitions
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
