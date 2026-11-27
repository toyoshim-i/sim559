use agent_man::RenderMode;
use clap::{Parser, Subcommand};
use sim559::disasm::disassemble_one;
use sim559::loader::{load_firmware_file, FirmwareFormat};
use sim559::mcp_server::{create_doc_engine, create_mcp_engine};
use sim559::memory::Memory;
use sim559::sim::{RunConfig, Simulator};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

#[derive(Parser)]
#[command(
    name = "sim559",
    version,
    about = "WCH CH559 (E8051) microcontroller simulator with VCD waveforms and agent-man MCP control",
    after_help = "Run 'sim559 guide' for embedded documentation and 'sim559 mcp' to start the MCP server."
)]
struct Cli {
    #[command(subcommand)]
    command: Commands,
}

#[derive(Subcommand)]
enum Commands {
    /// Run a CH559 firmware image (.hex, .ihx, .bin)
    Run {
        firmware: PathBuf,
        #[arg(long, help = "Maximum CPU cycles to execute")]
        cycles: Option<u64>,
        #[arg(long, help = "Maximum simulated duration in microseconds")]
        time_us: Option<f64>,
        #[arg(long, help = "Maximum instructions to execute")]
        max_instructions: Option<u64>,
        #[arg(long, help = "Output VCD waveform file path")]
        vcd: Option<PathBuf>,
        #[arg(long, value_delimiter = ',', help = "Comma-separated VCD signal groups (sys,gpio,timers,uart,spi,usb)")]
        vcd_signals: Option<Vec<String>>,
        #[arg(long, help = "JSON external stimulus file path")]
        stimulus: Option<PathBuf>,
        #[arg(long, help = "Echo UART0 TX bytes to stderr")]
        uart0_stdout: bool,
        #[arg(long, help = "Echo UART1 TX bytes to stderr")]
        uart1_stdout: bool,
        #[arg(long, default_value_t = true, action = clap::ArgAction::Set, help = "Stop when firmware executes self-jump halt loop")]
        stop_on_halt: bool,
    },
    /// Start the agent-man MCP server (stdio by default, or --http <addr>)
    Mcp {
        #[arg(long, help = "Serve MCP over HTTP at the specified address (e.g. 127.0.0.1:8080)")]
        http: Option<String>,
        #[arg(long, help = "Preload firmware file")]
        firmware: Option<PathBuf>,
        #[arg(long, help = "Start VCD recording to this file path")]
        vcd: Option<PathBuf>,
        #[arg(long, value_delimiter = ',', help = "Comma-separated VCD signal groups")]
        vcd_signals: Option<Vec<String>>,
        #[arg(long, help = "Preload JSON stimulus file")]
        stimulus: Option<PathBuf>,
    },
    /// Browse embedded documentation topics
    Guide {
        topic: Option<String>,
        #[arg(long, help = "Plain-text output formatted for AI agents")]
        agent: bool,
    },
    /// Explain a diagnostic code or specific topic ID
    Explain {
        code: String,
        #[arg(long, help = "Plain-text output formatted for AI agents")]
        agent: bool,
    },
    /// Disassemble a CH559 firmware image
    Disasm {
        firmware: PathBuf,
        #[arg(long, default_value_t = 0, help = "Start byte address")]
        addr: u16,
        #[arg(long, default_value_t = 32, help = "Number of instructions to disassemble")]
        count: usize,
    },
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let cli = Cli::parse();

    match cli.command {
        Commands::Run {
            firmware,
            cycles,
            time_us,
            max_instructions,
            vcd,
            vcd_signals,
            stimulus,
            uart0_stdout,
            uart1_stdout,
            stop_on_halt,
        } => {
            let mut sim = Simulator::new();
            sim.peripherals.uart0.echo_stdout = uart0_stdout;
            sim.peripherals.uart1.echo_stdout = uart1_stdout;
            sim.load_firmware_file(&firmware, FirmwareFormat::Auto, 0, true)?;

            if let Some(stim_path) = stimulus {
                sim.load_stimulus_file(&stim_path, true)?;
            }
            if let Some(vcd_path) = vcd {
                sim.start_vcd(Some(vcd_path), vcd_signals.as_deref())?;
            }

            let cfg = RunConfig {
                max_cycles: if cycles.is_none() && time_us.is_none() && max_instructions.is_none() {
                    Some(1_000_000)
                } else {
                    cycles
                },
                max_instructions,
                duration_us: time_us,
                stop_on_halt,
            };

            let outcome = sim.run(cfg);
            sim.vcd.stop()?;
            println!("{}", serde_json::to_string_pretty(&outcome)?);
        }
        Commands::Mcp {
            http,
            firmware,
            vcd,
            vcd_signals,
            stimulus,
        } => {
            let sim = Arc::new(Mutex::new(Simulator::new()));
            {
                let mut s = sim.lock().unwrap();
                if let Some(fw) = firmware {
                    s.load_firmware_file(fw, FirmwareFormat::Auto, 0, true)?;
                }
                if let Some(stim) = stimulus {
                    s.load_stimulus_file(stim, true)?;
                }
                if let Some(vcd_path) = vcd {
                    s.start_vcd(Some(vcd_path), vcd_signals.as_deref())?;
                }
            }
            let engine = create_mcp_engine(sim)?;
            if let Some(addr) = http {
                let server = engine.serve_http(&addr)?;
                let bound = server.local_addr();
                if !bound.ip().is_loopback() {
                    eprintln!(
                        "WARNING: sim559 MCP HTTP server bound to non-loopback address {bound} without authentication"
                    );
                }
                eprintln!("sim559 MCP HTTP listening on http://{bound}");
                let _ = server.join();
            } else {
                engine.serve_stdio()?;
            }
        }
        Commands::Guide { topic, agent } => {
            let engine = create_doc_engine();
            let mode = if agent { RenderMode::Agent } else { RenderMode::Terminal };
            println!("{}", engine.guide(topic.as_deref(), mode)?);
        }
        Commands::Explain { code, agent } => {
            let engine = create_doc_engine();
            let mode = if agent { RenderMode::Agent } else { RenderMode::Terminal };
            println!("{}", engine.explain(&code, mode)?);
        }
        Commands::Disasm {
            firmware,
            addr,
            count,
        } => {
            let img = load_firmware_file(&firmware, FirmwareFormat::Auto, 0)?;
            let mut mem = Memory::new();
            mem.load_firmware(&img);
            let mut cur = addr;
            for _ in 0..count {
                let (mnem, len) = disassemble_one(cur, |a| mem.read_code(a));
                let bytes: Vec<String> = (0..len)
                    .map(|i| format!("{:02X}", mem.read_code(cur.wrapping_add(i))))
                    .collect();
                println!("0x{cur:04X}: {:<10} {mnem}", bytes.join(" "));
                cur = cur.wrapping_add(len);
            }
        }
    }

    Ok(())
}
