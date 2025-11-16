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
        "stop-daemon" => {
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
        "playback" => {
            let float_buf = ring_buffer.lock().unwrap().clone();
            let byte_buf = f32_to_byte_vec(&float_buf);
            stream.write_all(&byte_buf).unwrap();
        }
        "save-buffer" => {
            save_audio(ring_buffer.clone());
            stream.write_all(b"OK saved").unwrap();
        }
        _ => {
            stream.write_all(b"ERR unknown command").unwrap();
        }
    }
}

fn f32_to_byte_vec(samples: &VecDeque<f32>) -> Vec<u8> {
    let mut byte_buf = Vec::with_capacity(samples.len() * 4);
    for &sample in samples {
        byte_buf.extend_from_slice(&sample.to_le_bytes());
    }
    byte_buf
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

// TODO: Handle when device is not available
fn capture_audio(ring_buffer: Arc<Mutex<AudioBuffer>>) {
    let host = cpal::default_host();

    let device_name = "HELIX Audio";

    let device = host
        .input_devices()
        .unwrap()
        .find(|d| d.name().map(|name| name == device_name).unwrap_or(false))
        .expect("input device not found");

    let config = device.default_input_config().unwrap();
    let sample_rate = config.sample_rate().0 as usize;
    let channels = config.channels() as usize;
    let max_samples = BUFFER_DURATION_SECS * sample_rate;

    let err_fn = |err| eprintln!("an error occurred on stream: {}", err);

    let data_fn = move |data: &[f32], _: &cpal::InputCallbackInfo| {
        let mut buf = ring_buffer.lock().unwrap();
        // data is interleaved: [L, R, L, R...]
        // average to mono (or store stereo properly)
        for frame in data.chunks(channels) {
            let mono = frame.iter().copied().sum::<f32>() / channels as f32;

            if buf.len() == max_samples {
                buf.pop_front();
            }
            buf.push_back(mono);
        }
    };

    let stream = device
        .build_input_stream(&config.config(), data_fn, err_fn, None)
        .unwrap();

    stream.play().unwrap();

    println!(
        "Started audio capture on device: {} ({} Hz)",
        device_name, sample_rate
    );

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

    let ring_buffer = Arc::new(Mutex::new(VecDeque::new()));

    // Start audio capture thread
    {
        let buf = ring_buffer.clone();
        thread::spawn(move || capture_audio(buf));
    }

    // Handle incoming client connections
    for stream in listener.incoming() {
        match stream {
            Ok(stream) => {
                let buf = ring_buffer.clone();
                thread::spawn(move || handle_client(stream, buf));
            }
            Err(e) => eprintln!("client failed: {}", e),
        }
    }
}
