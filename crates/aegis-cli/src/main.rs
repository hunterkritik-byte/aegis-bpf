use clap::{Parser, Subcommand};

#[derive(Parser)]
#[command(name = "aegis", about = "AEGIS-BPF diagnostics and management")]
struct Cli {
    #[command(subcommand)]
    cmd: Cmd,
}

#[derive(Subcommand)]
enum Cmd {
    /// Print supported platform and current project capabilities.
    Doctor,
}

fn main() {
    match Cli::parse().cmd {
        Cmd::Doctor => {
            println!("AEGIS-BPF 0.1.0");
            println!("Platform: Linux 6.1+ (target baseline)");
            println!("Architectures: x86_64, aarch64");
            println!("Sensor: Rust eBPF via Aya");
            println!("Mode: observe only");
            println!("Event: process execution (sched_process_exec)");
        }
    }
}
