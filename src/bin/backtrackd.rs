use std::os::unix::net::{UnixListener, UnixStream};
use std::io::{Read, Write};
use std::fs;
use std::thread;
use std::sync::{Arc, Mutex};
use backtrack::SOCKET_PATH;

fn handle_client(mut stream: UnixStream, shared_state: Arc<Mutex<String>>) {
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
            let st = shared_state.lock().unwrap().clone();
            stream.write_all(st.as_bytes()).unwrap();
        }
        "save" => {
            // Dump current ring buffer to file (placeholder)
            *shared_state.lock().unwrap() = "saved".into();
            stream.write_all(b"OK saved").unwrap();
        }
        _ => {
            stream.write_all(b"ERR unknown command").unwrap();
        }
    }
}

fn main() {
    let socket_path = SOCKET_PATH;

    // Remove old socket if it exists
    let _ = fs::remove_file(socket_path);

    let listener = UnixListener::bind(socket_path).expect("Failed to bind socket");

    println!("daemon running: {}", socket_path);

    // This will later hold your ring buffer or recorder state.
    let shared_state = Arc::new(Mutex::new("ready".into()));

    for stream in listener.incoming() {
        match stream {
            Ok(stream) => {
                let st = shared_state.clone();
                thread::spawn(|| handle_client(stream, st));
            }
            Err(e) => eprintln!("client failed: {}", e),
        }
    }
}
