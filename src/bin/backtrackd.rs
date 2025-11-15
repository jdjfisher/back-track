use backtrack::{BUFFER_DURATION_SECS, SOCKET_PATH};
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use std::collections::VecDeque;
use std::fs;
use std::io::{Read, Write};
use std::os::unix::net::{UnixListener, UnixStream};
use std::sync::{Arc, Mutex};
use std::thread;

type AudioBuffer = VecDeque<f32>;

// This is an assumption for now
const SAMPLE_RATE: usize = 44100;

fn handle_client(mut stream: UnixStream, ring_buffer: Arc<Mutex<AudioBuffer>>) {
    let mut buf = [0u8; 256];
    let n = stream.read(&mut buf).unwrap();
    let cmd = String::from_utf8_lossy(&buf[..n]).to_string();

    match cmd.as_str() {
        "" => {
            return;
        }
        "stop" => {
            stream.write_all(b"OK stopping").unwrap();
            std::process::exit(0);
        }
        "status" => {
            let buffer_len = {
                let st = ring_buffer.lock().unwrap();
                st.len()
            };
            let seconds_captured = buffer_len as f32 / SAMPLE_RATE as f32;
            let status_msg = format!(
                "OK running, buffer size: {} samples, time captured: {:.2} seconds",
                buffer_len, seconds_captured
            );
            stream.write_all(status_msg.as_bytes()).unwrap();
        }
        "save" => {
            save_audio(ring_buffer.clone());
            stream.write_all(b"OK saved").unwrap();
        }
        _ => {
            stream.write_all(b"ERR unknown command").unwrap();
        }
    }
}

fn save_audio(ring_buffer: Arc<Mutex<AudioBuffer>>) {
    let spec = hound::WavSpec {
        channels: 1,
        sample_rate: 44100,
        bits_per_sample: 16,
        sample_format: hound::SampleFormat::Int,
    };

    let mut writer = hound::WavWriter::create("backtrack_output.wav", spec).unwrap();

    let buf = ring_buffer.lock().unwrap();
    for &sample in buf.iter() {
        let scaled_sample = (sample * i16::MAX as f32) as i16;
        writer.write_sample(scaled_sample).unwrap();
    }

    writer.finalize().unwrap();
}

fn capture_audio(ring_buffer: Arc<Mutex<AudioBuffer>>, max_samples: usize) {
    let host = cpal::default_host();
    let device = host
        .default_input_device()
        .expect("no input device available");
    let config = device.default_input_config().unwrap();

    let err_fn = |err| eprintln!("an error occurred on stream: {}", err);

    let data_fn = move |data: &[f32], _: &cpal::InputCallbackInfo| {
        let mut buf = ring_buffer.lock().unwrap();
        for &sample in data {
            if buf.len() == max_samples {
                buf.pop_front(); // remove oldest
            }
            buf.push_back(sample); // add newest
        }
    };

    let stream = device
        .build_input_stream(&config.config(), data_fn, err_fn, None)
        .unwrap();

    stream.play().unwrap();

    loop {
        thread::sleep(std::time::Duration::from_secs(1));
    }
}

fn main() {
    let socket_path = SOCKET_PATH;

    // Remove old socket if it exists
    let _ = fs::remove_file(socket_path);

    let listener = UnixListener::bind(socket_path).expect("Failed to bind socket");

    println!("daemon running: {}", socket_path);

    let max_samples = SAMPLE_RATE * BUFFER_DURATION_SECS;
    let ring_buffer = Arc::new(Mutex::new(VecDeque::with_capacity(max_samples)));

    // Start audio capture thread
    {
        let st = ring_buffer.clone();
        thread::spawn(move || capture_audio(st, max_samples));
    }

    for stream in listener.incoming() {
        match stream {
            Ok(stream) => {
                let st = ring_buffer.clone();
                thread::spawn(move || handle_client(stream, st));
            }
            Err(e) => eprintln!("client failed: {}", e),
        }
    }
}
