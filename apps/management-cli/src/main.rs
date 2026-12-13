mod status;
mod voice;

use std::{net::SocketAddr, path::PathBuf};

use anyhow::{Result, ensure};
use clap::{Parser, Subcommand};
use echo_protocol::{HEALTH_PATH, READY_PATH};

#[derive(Parser)]
#[command(about = "Check the Echo AI Core and simulate a voice turn")]
struct Args {
    #[arg(long, global = true, default_value = "127.0.0.1:8780")]
    address: SocketAddr,
    #[arg(long, global = true)]
    json: bool,
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    Health,
    Ready,
    Voice {
        #[command(subcommand)]
        command: VoiceCommand,
    },
}

#[derive(Subcommand)]
enum VoiceCommand {
    Test {
        /// Input WAV with mono 16-bit PCM at 16 or 24 kHz. Defaults to a test tone.
        #[arg(long)]
        input: Option<PathBuf>,
        /// Save the reply to a new WAV file.
        #[arg(long)]
        output: Option<PathBuf>,
    },
}

#[tokio::main]
async fn main() -> Result<()> {
    let args = Args::parse();
    ensure!(
        args.address.ip().is_loopback(),
        "use a loopback Core address"
    );

    match args.command {
        Command::Health => status::query(args.address, HEALTH_PATH, args.json).await,
        Command::Ready => status::query(args.address, READY_PATH, args.json).await,
        Command::Voice {
            command: VoiceCommand::Test { input, output },
        } => voice::test(args.address, input.as_deref(), output.as_deref(), args.json).await,
    }
}
