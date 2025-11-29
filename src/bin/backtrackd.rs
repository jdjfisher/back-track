use backtrack::CONFIG;
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use std::collections::VecDeque;
use std::fs;
use std::io::{Read, Write};
use std::os::unix::net::{UnixListener, UnixStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

#[derive(Clone)]
struct Capture {
    ring_buffer: VecDeque<f32>,
    sample_rate: usize,
    channels: usize,
}

impl Capture {
    fn duration(&self) -> f32 {
        self.ring_buffer.len() as f32 / self.sample_rate as f32
    }
}

type SharedCapture = Arc<Mutex<Option<Capture>>>;

fn handle_client(mut stream: UnixStream, capture: Option<Capture>) {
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
        "status" => match &capture {
            None => {
                stream
                    .write_all(b"OK running, no audio captured yet")
                    .unwrap();
                return;
            }
            Some(capture) => {
                let status_msg = format!("OK running, captured: {:.2} seconds", capture.duration());
                stream.write_all(status_msg.as_bytes()).unwrap();
            }
        },
        "playback" => match &capture {
            None => {
                stream.write_all(b"ERR no audio captured").unwrap();
                return;
            }
            Some(capture) => {
                let float_buf = capture.ring_buffer.clone();
                let byte_buf = f32_to_byte_vec(&float_buf);
                stream.write_all(&byte_buf).unwrap();
            }
        },
        "save-buffer" => match capture {
            Some(capture) => {
                save_audio(capture);
                stream
                    .write_all(b"OK saved to backtrack_output.wav")
                    .unwrap();
            }
            None => {
                stream.write_all(b"ERR no audio captured").unwrap();
            }
        },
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

fn save_audio(capture: Capture) {
    let spec = hound::WavSpec {
        channels: capture.channels as u16,
        sample_rate: capture.sample_rate as u32,
        bits_per_sample: 16,
        sample_format: hound::SampleFormat::Int,
    };

    let mut writer = hound::WavWriter::create("backtrack_output.wav", spec).unwrap();

    for &sample in capture.ring_buffer.iter() {
        let scaled_sample = (sample * i16::MAX as f32) as i16;
        writer.write_sample(scaled_sample).unwrap();
    }

    writer.finalize().unwrap();
}

fn try_capture_audio(shared_capture: SharedCapture) {
    loop {
        match std::panic::catch_unwind(|| capture_audio(shared_capture.clone())) {
            Ok(_) => {}
            Err(e) => {
                eprintln!("Audio capture thread panicked: {:?}", e);
            }
        }

        let reconnect_secs = CONFIG.capture.input_reconnect_secs;

        eprintln!(
            "Reconnecting to input device in {} seconds...",
            reconnect_secs
        );
        thread::sleep(Duration::from_secs(reconnect_secs));
    }
}

// TODO: Throw proper errors instead of panicking
fn capture_audio(shared_capture: SharedCapture) {
    let host = cpal::default_host();

    let device_name = CONFIG.capture.input_device_name.as_str();

    let device = host
        .input_devices()
        .unwrap()
        .find(|d| d.name().map(|name| name == device_name).unwrap_or(false))
        .expect("input device not found");

    let config = device.default_input_config().unwrap();
    let sample_rate = config.sample_rate().0 as usize;
    let channels = config.channels() as usize;
    let max_samples = CONFIG.capture.buffer_duration_secs * sample_rate;

    let stream_active = Arc::new(AtomicBool::new(true));
    let stream_active_clone = stream_active.clone();

    let err_fn = move |err| {
        eprintln!("Stream error: {err}");
        stream_active_clone.store(false, Ordering::SeqCst);
    };

    let data_fn = move |data: &[f32], _: &cpal::InputCallbackInfo| {
        let mut capture = shared_capture.lock().unwrap();

        if capture.is_none() {
            *capture = Some(Capture {
                ring_buffer: VecDeque::with_capacity(max_samples),
                sample_rate,
                channels,
            });
        }

        let buf = &mut capture.as_mut().unwrap().ring_buffer;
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

    while stream_active.load(Ordering::SeqCst) {
        thread::sleep(Duration::from_millis(200));
    }
}

fn main() {
    let socket_path = CONFIG.socket_path.as_str();

    // Remove old socket if it exists
    let _ = fs::remove_file(socket_path);

    let listener = UnixListener::bind(socket_path).expect("Failed to bind socket");

    println!("daemon running: {}", socket_path);

    let shared_capture = Arc::new(Mutex::new(None));

    // Start audio capture thread
    {
        let capture_clone = shared_capture.clone();
        thread::spawn(move || try_capture_audio(capture_clone));
    }

    // Handle incoming client connections
    for stream in listener.incoming() {
        match stream {
            Ok(stream) => {
                let capture = shared_capture.lock().unwrap().clone();
                thread::spawn(move || handle_client(stream, capture));
            }
            Err(e) => eprintln!("client failed: {}", e),
        }
    }
}
