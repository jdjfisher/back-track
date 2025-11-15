use std::os::unix::net::UnixStream;
use std::io::{Read, Write};
use clap::{Parser, Subcommand};
use backtrack::SOCKET_PATH;

#[derive(Parser)]
#[command(name = "backtrack")]
struct Cli {
    #[command(subcommand)]
    command: Command
}

#[derive(Subcommand)]
enum Command {
    Save,
    Status,
}

fn main() {
    let cli = Cli::parse();
    let mut stream = UnixStream::connect(SOCKET_PATH)
        .expect("daemon not running. start backtrackd first");

    match cli.command {
        Command::Save => {
            stream.write_all(b"save").unwrap();
        }
        Command::Status => {
            stream.write_all(b"status").unwrap();
        }
    }

    let mut buf = [0u8; 256];
    let n = stream.read(&mut buf).unwrap();
    println!("{}", String::from_utf8_lossy(&buf[..n]));
}
