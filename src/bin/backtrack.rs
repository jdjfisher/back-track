use backtrack::SOCKET_PATH;
use clap::{Parser, Subcommand};
use std::io::{Read, Write};
use std::os::unix::net::UnixStream;

#[derive(Parser)]
#[command(name = "backtrack")]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    Start,
    Stop,
    Status,
    Save,
}

fn main() {
    let cli = Cli::parse();

    match cli.command {
        Command::Start => {
            start_daemon();
            return;
        }
        Command::Stop => {
            send_command("stop");
        }
        Command::Status => {
            send_command("status");
        }
        Command::Save => {
            send_command("save");
        }
    }
}

fn send_command(cmd: &str) {
    let mut stream =
        UnixStream::connect(SOCKET_PATH).expect("daemon not running. start backtrackd first");
    stream.write_all(cmd.as_bytes()).unwrap();

    let mut buf = [0u8; 256];
    let n = stream.read(&mut buf).unwrap();
    println!("{}", String::from_utf8_lossy(&buf[..n]));
}

fn start_daemon() {
    if UnixStream::connect(SOCKET_PATH).is_ok() {
        println!("backtrackd already running");
        return;
    }

    std::process::Command::new("backtrackd")
        .spawn()
        .expect("failed to start backtrackd");

    println!("backtrackd started");
}
