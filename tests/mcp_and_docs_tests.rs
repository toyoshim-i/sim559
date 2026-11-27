use agent_man::mcp::HandlerResult;
use serde_json::{json, Value};
use sim559::mcp_server::create_mcp_engine;
use sim559::sim::Simulator;
use std::sync::{Arc, Mutex};

fn rpc(engine: &agent_man::DocEngine, method: &str, params: Value) -> Value {
    let req = json!({
        "jsonrpc": "2.0",
        "id": 1,
        "method": method,
        "params": params
    })
    .to_string();
    match engine.handle(&req) {
        HandlerResult::Ready(Some(resp)) => serde_json::from_str(&resp).unwrap(),
        HandlerResult::Ready(None) => panic!("Unexpected empty Ready response"),
        HandlerResult::Pending(_) => panic!("Unexpected Pending response"),
    }
}

#[test]
fn test_docs_integrity_and_tool_schemas() {
    let sim = Arc::new(Mutex::new(Simulator::new()));
    let engine = create_mcp_engine(sim).unwrap();

    let broken = engine.broken_links();
    assert!(broken.is_empty(), "Broken doc links: {broken:?}");

    let tool_issues = engine.check_tools();
    assert!(tool_issues.is_empty(), "Tool validation issues: {tool_issues:?}");
}

#[test]
fn test_mcp_json_rpc_end_to_end() {
    let sim = Arc::new(Mutex::new(Simulator::new()));
    let engine = create_mcp_engine(sim).unwrap();

    let init = rpc(&engine, "initialize", json!({}));
    assert_eq!(init["result"]["serverInfo"]["name"], "sim559");

    let tools = rpc(&engine, "tools/list", json!({}));
    let list = tools["result"]["tools"].as_array().unwrap();
    // 2 built-in (doc_list, doc_read) + 19 simulator tools = 21
    assert_eq!(list.len(), 21);

    let res_list = rpc(&engine, "resources/list", json!({}));
    assert!(!res_list["result"]["resources"].as_array().unwrap().is_empty());

    let doc_read = rpc(
        &engine,
        "tools/call",
        json!({"name": "doc_read", "arguments": {"id": "E001"}}),
    );
    let doc_text = doc_read["result"]["content"][0]["text"].as_str().unwrap();
    assert!(doc_text.contains("SAFE_MOD"));

    // Load Intel HEX program: MOV A, #0x42 (74 42), MOV P1, A (F5 90), SJMP $ (80 FE)
    // :060000007442F59080FE41
    let hex = ":060000007442F59080FE41\n:00000001FF\n";
    let load = rpc(
        &engine,
        "tools/call",
        json!({"name": "load_firmware", "arguments": {"hex_content": hex}}),
    );
    assert!(!load["result"]["isError"].as_bool().unwrap_or(false));

    let bp = rpc(
        &engine,
        "tools/call",
        json!({"name": "breakpoint", "arguments": {"action": "add", "kind": "pc", "address": 4}}),
    );
    assert!(!bp["result"]["isError"].as_bool().unwrap_or(false));

    let run = rpc(
        &engine,
        "tools/call",
        json!({"name": "run", "arguments": {"max_cycles": 100, "stop_on_halt": true}}),
    );
    let run_text = run["result"]["content"][0]["text"].as_str().unwrap();
    let run_val: Value = serde_json::from_str(run_text).unwrap();
    assert_eq!(run_val["state"]["acc"], 0x42);
    assert_eq!(run_val["state"]["pc"], 4);

    let gpio = rpc(
        &engine,
        "tools/call",
        json!({"name": "gpio_state", "arguments": {"port": 1}}),
    );
    let gpio_text = gpio["result"]["content"][0]["text"].as_str().unwrap();
    let gpio_val: Value = serde_json::from_str(gpio_text).unwrap();
    assert_eq!(gpio_val["ports"][0]["latch"], "0x42");
}
