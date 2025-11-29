use backtrack::CONFIG;
use clap::{Parser, Subcommand};
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use std::io::{Read, Write};
use std::os::unix::net::UnixStream;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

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
    Play,
    Save,
}

fn main() {
    let cli = Cli::parse();

    match cli.command {
        Command::Start => {
            start_daemon();
        }
        Command::Stop => {
            send_command_and_print_response("stop-daemon");
        }
        Command::Status => {
            send_command_and_print_response("status");
        }
        Command::Play => {
            let mut stream = send_command("playback");

            let mut byte_buf = Vec::new();
            stream.read_to_end(&mut byte_buf).unwrap();
            let buf = bytes_to_f32_vec(&byte_buf);

            play_audio(buf);
        }
        Command::Save => {
            send_command_and_print_response("save-buffer");
        }
    }
}

fn bytes_to_f32_vec(bytes: &[u8]) -> Vec<f32> {
    assert!(bytes.len() % 4 == 0);

    bytes
        .chunks_exact(4)
        .map(|chunk| f32::from_le_bytes(chunk.try_into().unwrap()))
        .collect()
}

fn send_command_and_print_response(cmd: &str) {
    let mut stream = send_command(cmd);

    let response = read_text_response(&mut stream);
    println!("{}", response);
}

fn send_command(cmd: &str) -> UnixStream {
    let mut stream = UnixStream::connect(CONFIG.socket_path.clone())
        .expect("daemon not running. start backtrackd first");
    stream.write_all(cmd.as_bytes()).unwrap();
    stream
}

fn read_text_response(stream: &mut UnixStream) -> String {
    let mut buf = [0u8; 256];
    let n = stream.read(&mut buf).unwrap();
    String::from_utf8_lossy(&buf[..n]).to_string()
}

fn play_audio(samples: Vec<f32>) {
    let host = cpal::default_host();

    let device_name = CONFIG.playback.output_device_name.clone();

    let device = match device_name {
        Some(ref name) => host
            .output_devices()
            .unwrap()
            .find(|d| d.name().map(|n| n == *name).unwrap_or(false))
            .expect("specified output device not found"),
        None => host
            .default_output_device()
            .expect("no default output device available"),
    };

    let config = device.default_output_config().unwrap();
    let sample_rate = config.sample_rate().0 as usize;
    let channels = config.channels() as usize;

    let finished = Arc::new(AtomicBool::new(false));
    let finished_clone = finished.clone();
    let mut audio_iter = samples.into_iter();

    let stream = device
        .build_output_stream(
            &config.into(),
            move |output: &mut [f32], _| {
                for frame in output.chunks_mut(channels) {
                    if let Some(s) = audio_iter.next() {
                        let scaled_sample = s * CONFIG.playback.volume;

                        for sample in frame.iter_mut() {
                            *sample = scaled_sample; // duplicate mono to all channels
                        }
                    } else {
                        for sample in frame.iter_mut() {
                            *sample = 0.0;
                        }
                        finished_clone.store(true, Ordering::SeqCst);
                    }
                }
            },
            |err| eprintln!("output stream error: {:?}", err),
            None,
        )
        .unwrap();

    stream.play().unwrap();

    println!(
        "Playing audio on device: {} ({} Hz)",
        device.name().unwrap(),
        sample_rate
    );

    while !finished.load(Ordering::SeqCst) {
        std::thread::sleep(Duration::from_millis(100));
    }
}

fn start_daemon() {
    if UnixStream::connect(CONFIG.socket_path.clone()).is_ok() {
        println!("backtrackd already running");
        return;
    }

    std::process::Command::new("backtrackd")
        .spawn()
        .expect("failed to start backtrackd");

    println!("backtrackd started");
}
