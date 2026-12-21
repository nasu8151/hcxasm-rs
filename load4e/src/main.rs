use std::io::{Read, Write};
use std::process;
use std::sync::mpsc;
use std::thread;
use std::time::Duration;

use clap::{Args, Parser, Subcommand};
use serialport::SerialPort;

#[derive(Parser, Debug)]
#[command(
    name = "load4e",
    version = "2.0.1",
    about = "Load binary data to HC4e via serial port"
)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand, Debug)]
enum Command {
    /// Load an Intel HEX file to HC4e
    Load(LoadArgs),
    /// Read registers from HC4e
    Register(CommonArgs),
    /// Alias for register
    Reg(CommonArgs),
    /// Trace execution on HC4e
    Trace(CommonArgs),
}

#[derive(Args, Debug)]
struct LoadArgs {
    /// Path to the Intel HEX file to load
    #[arg(long)]
    file: String,

    #[command(flatten)]
    common: CommonArgs,
}

#[derive(Args, Debug)]
struct CommonArgs {
    /// Serial port to use (e.g. COM3 or /dev/ttyUSB0)
    #[arg(long, required = true)]
    port: String,

    /// Baud rate for serial communication
    #[arg(long, default_value = "115200")]
    baudrate: u32,

    /// Output in JSON format
    #[arg(short = 'j', long)]
    json: bool,
}

fn open_port(port: &str, baudrate: u32) -> Box<dyn SerialPort> {
    serialport::new(port, baudrate)
        .timeout(Duration::from_millis(1000))
        .open()
        .unwrap_or_else(|e| {
            eprintln!("Serial communication error: {}", e);
            process::exit(1);
        })
}

fn cmd_load(args: &LoadArgs) {
    let hex_data = match std::fs::read(&args.file) {
        Ok(d) => d,
        Err(_) => {
            eprintln!("Error: File '{}' not found.", args.file);
            process::exit(1);
        }
    };

    let mut port = open_port(&args.common.port, args.common.baudrate);
    println!(
        "Loading data to HC4e via {} at {} baud...",
        args.common.port, args.common.baudrate
    );

    port.write_all(b"l\n").unwrap_or_else(|e| {
        eprintln!("Serial write error: {}", e);
        process::exit(1);
    });
    thread::sleep(Duration::from_millis(500));

    port.write_all(&hex_data).unwrap_or_else(|e| {
        eprintln!("Serial write error: {}", e);
        process::exit(1);
    });

    let mut result = Vec::new();
    thread::sleep(Duration::from_millis(100));
    let bytes_available = port.bytes_to_read().unwrap_or(0);
    if bytes_available > 0 {
        let mut buf = vec![0u8; bytes_available as usize];
        port.read_exact(&mut buf).ok();
        result.extend_from_slice(&buf);
    }

    if result.windows(5).any(|w| w == b"[OK]") {
        println!("Data loaded successfully.");
    } else {
        eprintln!("Error: Failed to load data.");
        eprintln!(
            "Device response: {}",
            String::from_utf8_lossy(&result)
        );
        process::exit(1);
    }
}

fn parse_regs(line: &str) -> Option<Vec<i64>> {
    let parts: Vec<i64> = line
        .trim()
        .split(',')
        .filter_map(|s| s.trim().parse().ok())
        .collect();
    if parts.len() >= 18 { Some(parts) } else { None }
}

fn print_regs(regs: &[i64], json: bool) {
    if json {
        let regs_arr: Vec<i64> = regs[..16].to_vec();
        let obj = serde_json::json!({
            "regs": regs_arr,
            "pc": regs[16],
            "inst": regs[17],
        });
        println!("{}", obj);
    } else {
        for i in 0..16 {
            print!("R{}: {}  ", i, regs[i]);
        }
        println!();
        println!("PC: {}, INST: {}", regs[16], regs[17]);
    }
}

fn cmd_register(args: &CommonArgs) {
    let mut port = open_port(&args.port, args.baudrate);
    port.write_all(b"rc\n").unwrap_or_else(|e| {
        eprintln!("Serial write error: {}", e);
        process::exit(1);
    });

    // Read two lines: discard header, then parse register CSV
    let mut line = String::new();
    read_line_from_port(port.as_mut(), &mut line);
    line.clear();
    read_line_from_port(port.as_mut(), &mut line);

    if let Some(regs) = parse_regs(&line) {
        print_regs(&regs, args.json);
    } else {
        eprintln!("Error: Unexpected response: {}", line.trim());
        process::exit(1);
    }
}

fn read_line_from_port(port: &mut dyn SerialPort, buf: &mut String) {
    let mut byte = [0u8; 1];
    loop {
        match port.read(&mut byte) {
            Ok(0) | Err(_) => break,
            Ok(_) => {
                let ch = byte[0] as char;
                buf.push(ch);
                if ch == '\n' {
                    break;
                }
            }
        }
    }
}

fn cmd_trace(args: &CommonArgs) {
    let mut port = open_port(&args.port, args.baudrate);

    if !args.json {
        println!(
            "Tracing execution on HC4e via {} at {} baud...",
            args.port, args.baudrate
        );
    }

    port.write_all(b"t\n").unwrap_or_else(|e| {
        eprintln!("Serial write error: {}", e);
        process::exit(1);
    });

    // Discard two header lines
    let mut line = String::new();
    read_line_from_port(port.as_mut(), &mut line);
    line.clear();
    read_line_from_port(port.as_mut(), &mut line);
    drop(port);

    // Channel for stdin -> serial worker
    let (tx, rx) = mpsc::channel::<String>();

    let json = args.json;
    let port2 = open_port(&args.port, args.baudrate);

    let worker = thread::spawn(move || {
        let mut port = port2;
        loop {
            // Check for queued stdin commands first
            if let Ok(cmd) = rx.try_recv() {
                let _ = port.write_all(format!("{}\n", cmd).as_bytes());
                if cmd.trim().eq_ignore_ascii_case("q") {
                    break;
                }
            }

            let mut line = String::new();
            read_line_from_port(port.as_mut(), &mut line);
            if line.trim().is_empty() {
                continue;
            }
            if let Some(regs) = parse_regs(&line) {
                print_regs(&regs, json);
            }
        }
        let _ = port.write_all(b"\x03\n");
    });

    loop {
        let mut input = String::new();
        match std::io::stdin().read_line(&mut input) {
            Ok(0) | Err(_) => break,
            Ok(_) => {}
        }
        let trimmed = input.trim().to_string();
        let quit = trimmed.eq_ignore_ascii_case("q");
        tx.send(trimmed).ok();
        if quit {
            break;
        }
    }

    worker.join().ok();
}

fn main() {
    let cli = Cli::parse();
    match &cli.command {
        Command::Load(args) => cmd_load(args),
        Command::Register(args) | Command::Reg(args) => cmd_register(args),
        Command::Trace(args) => cmd_trace(args),
    }
}
