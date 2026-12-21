use std::path::{Path, PathBuf};
use std::process;

use clap::{Parser, ValueEnum};
use hcxasm::assembler::{LinkState, adrlist_to_bitstream, assemble};
use hcxasm::output::{write_binary, write_intel_hex, write_list, write_verilog_hex};
use hcxasm::preprocessor::{Defines, Macros, preprocess};

#[derive(Debug, Clone, ValueEnum)]
enum Architecture {
    #[value(name = "HC4")]
    Hc4,
    #[value(name = "HC4E")]
    Hc4e,
    #[value(name = "HC4XR")]
    Hc4xr,
}

impl Architecture {
    fn as_str(&self) -> &'static str {
        match self {
            Architecture::Hc4 => "HC4",
            Architecture::Hc4e => "HC4E",
            Architecture::Hc4xr => "HC4XR",
        }
    }
}

#[derive(Debug, Clone, ValueEnum)]
enum OutputFormat {
    Binary,
    Hex,
    Ihex,
    Vhex,
    Text,
    List,
}

#[derive(Parser, Debug)]
#[command(
    name = "hcxasm",
    version = "2.0.1",
    about = "HCx(HC4/4e/4XR/8) series Assembler",
    after_help = "Output Formats:\n  \
        binary     : Binary file (.bin)\n  \
        ihex       : Intel HEX file (.hex)\n  \
        hex, vhex  : Verilog HEX file (.hex)\n  \
        list, text : List file with source code correspondence (.lst)\n\n\
        Examples:\n  \
        hcxasm program.asm\n  \
        hcxasm program.asm -o output.bin\n  \
        hcxasm program.asm -a HC4E -f ihex\n  \
        hcxasm program.asm -o program.hex -f ihex -v"
)]
struct Args {
    /// Input assembly file (.asm)
    input_file: PathBuf,

    /// Output file name (default: input file name with appropriate extension)
    #[arg(short, long)]
    output: Option<PathBuf>,

    /// Target architecture
    #[arg(short, long, value_enum, default_value = "HC4")]
    architecture: Architecture,

    /// Output format
    #[arg(short, long, value_enum, default_value = "binary")]
    format: OutputFormat,

    /// Enable verbose output messages
    #[arg(short, long)]
    verbose: bool,

    /// Suppress output messages
    #[arg(short, long)]
    quiet: bool,

    /// Additional include path for .INCLUDE directives
    #[arg(short = 'L', long = "include-path", action = clap::ArgAction::Append)]
    include_path: Vec<PathBuf>,
}

fn determine_output_path(input: &Path, output: Option<&Path>, format: &OutputFormat) -> PathBuf {
    if let Some(out) = output {
        return out.to_path_buf();
    }
    let stem = input.file_stem().unwrap_or_default();
    let ext = match format {
        OutputFormat::Binary => "bin",
        OutputFormat::Ihex | OutputFormat::Hex | OutputFormat::Vhex => "hex",
        OutputFormat::Text | OutputFormat::List => "lst",
    };
    PathBuf::from(stem).with_extension(ext)
}

fn main() {
    let args = Args::parse();

    if !args.input_file.exists() {
        eprintln!(
            "[Error] Input file '{}' does not exist.",
            args.input_file.display()
        );
        process::exit(1);
    }

    let output_path = determine_output_path(
        &args.input_file,
        args.output.as_deref(),
        &args.format,
    );

    if args.verbose {
        println!("HCX Assembler");
        println!("Input file: {}", args.input_file.display());
        println!("Output file: {}", output_path.display());
        println!("Output format: {:?}", args.format);
        println!();
    }

    let source = match std::fs::read_to_string(&args.input_file) {
        Ok(s) => s,
        Err(e) => {
            eprintln!(
                "[Error] Cannot read file '{}': {}",
                args.input_file.display(),
                e
            );
            process::exit(1);
        }
    };

    let lines: Vec<String> = source.lines().map(|l| l.to_string()).collect();

    // Build include paths: input file's dir + user-specified + built-in include/
    let exe_dir = std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|p| p.to_path_buf()));
    let builtin_include = exe_dir
        .as_deref()
        .map(|d| d.join("include"))
        .unwrap_or_else(|| PathBuf::from("include"));

    // Also try relative to executable's parent dirs (for dev builds in target/)
    let project_include = find_project_include(&args.input_file);

    let mut include_paths: Vec<PathBuf> = Vec::new();
    if let Some(parent) = args.input_file.parent() {
        include_paths.push(parent.to_path_buf());
    }
    include_paths.extend(args.include_path.iter().cloned());
    if let Some(pi) = project_include {
        include_paths.push(pi);
    }
    include_paths.push(builtin_include);

    let mut defines = Defines::new();
    let mut macros = Macros::new();
    let mut address = 0usize;

    let processed_lines = match preprocess(
        &lines,
        false,
        0,
        &include_paths,
        &mut defines,
        &mut macros,
        &mut address,
    ) {
        Ok(pl) => pl,
        Err(e) => {
            eprintln!("{}", e);
            process::exit(1);
        }
    };

    if args.verbose {
        println!("[Info] Preprocessed {} lines.", processed_lines.len());
    }

    let code: Vec<(String, usize)> = processed_lines
        .iter()
        .map(|(line, lineno, _, _)| (line.clone(), *lineno))
        .collect();

    let mut ls = LinkState::new();
    let machine_code = match assemble(&code, &mut ls, args.architecture.as_str()) {
        Ok(mc) => mc,
        Err(e) => {
            eprintln!("{}", e);
            process::exit(1);
        }
    };

    let bitstream = adrlist_to_bitstream(&machine_code, 0xFF);

    let result = match args.format {
        OutputFormat::Binary => write_binary(&output_path, &bitstream),
        OutputFormat::Ihex => write_intel_hex(&output_path, &bitstream),
        OutputFormat::Hex | OutputFormat::Vhex => write_verilog_hex(&output_path, &bitstream),
        OutputFormat::Text | OutputFormat::List => {
            write_list(&output_path, &processed_lines, &machine_code, &ls)
        }
    };

    if let Err(e) = result {
        eprintln!("{}", e);
        process::exit(1);
    }

    if !args.quiet {
        println!(
            "[Info] Assembled {} lines into {} bytes.",
            processed_lines.len(),
            bitstream.len()
        );
        if args.verbose {
            println!("[Info] Architecture: {}", args.architecture.as_str());
            println!("[Info] Output format: {:?}", args.format);
            println!("[Info] Defined labels:");
            let mut labels: Vec<(&String, &usize)> = ls.labels.iter().collect();
            labels.sort_by_key(|(_, &addr)| addr);
            for (label, addr) in labels {
                println!("       {}: {:04X}", label, addr);
            }
        }
        println!(
            "[OK] Done. Output written to '{}'.",
            output_path.display()
        );
    }
}

/// Walk up from the input file looking for an `include/` directory (for dev usage).
fn find_project_include(input: &Path) -> Option<PathBuf> {
    let mut dir = input.parent()?.to_path_buf();
    for _ in 0..5 {
        let candidate = dir.join("include");
        if candidate.is_dir() {
            return Some(candidate);
        }
        dir = dir.parent()?.to_path_buf();
    }
    None
}
