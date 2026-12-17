//! Runs a GGUF speech model on the GPU behind the same local WebSocket protocol
//! as sherpa-onnx-offline-websocket-server, so parakeetWsServer.js can start
//! either one: parakeet-gpu-ws --model=<gguf> --port=<port>
//!
//! One message in: i32 sample rate, i32 byte length, f32 samples (may be split).
//! One text message out: {"text": "..."}. "Done" ends the connection.
//! Exits with an error when no GPU is usable; the app then starts sherpa instead.

use std::net::{TcpListener, TcpStream};
use std::sync::{Arc, Mutex};
use transcribe_cpp::{Model, RunOptions, Session};
use tungstenite::{accept, Message};

const MAX_AUDIO_BYTES: usize = 16_000 * 4 * 60 * 30;

type AnyError = Box<dyn std::error::Error>;

fn arg(name: &str) -> Option<String> {
    let prefix = format!("--{name}=");
    std::env::args().find_map(|a| a.strip_prefix(&prefix).map(str::to_owned))
}

fn serve(stream: TcpStream, session: &Mutex<Session>) -> Result<(), AnyError> {
    stream.set_nodelay(true)?;
    let mut ws = accept(stream).map_err(|e| e.to_string())?;
    let mut pending: Vec<u8> = Vec::new();
    loop {
        match ws.read()? {
            Message::Binary(data) => {
                pending.extend_from_slice(&data);
                if pending.len() < 8 {
                    continue;
                }
                let rate = i32::from_le_bytes(pending[0..4].try_into()?);
                let bytes = i32::from_le_bytes(pending[4..8].try_into()?);
                if rate != 16_000 || bytes < 0 || bytes % 4 != 0 || bytes as usize > MAX_AUDIO_BYTES {
                    return Err(format!("unsupported audio: {rate} Hz, {bytes} bytes").into());
                }
                let end = 8 + bytes as usize;
                if pending.len() < end {
                    continue;
                }
                let pcm: Vec<f32> = pending[8..end]
                    .chunks_exact(4)
                    .map(|b| f32::from_le_bytes([b[0], b[1], b[2], b[3]]))
                    .collect();
                pending.clear();
                let text = if pcm.is_empty() {
                    String::new()
                } else {
                    let mut session = session.lock().unwrap_or_else(|e| e.into_inner());
                    session.run(&pcm, &RunOptions::default())?.text
                };
                let reply = serde_json::json!({ "text": text.trim() }).to_string();
                ws.send(Message::text(reply))?;
            }
            Message::Text(t) if t.as_str() == "Done" => {
                let _ = ws.close(None);
            }
            Message::Close(_) => return Ok(()),
            _ => {}
        }
    }
}

fn main() -> Result<(), AnyError> {
    let path = arg("model").ok_or("--model is required")?;
    let port: u16 = arg("port").ok_or("--port is required")?.parse()?;
    let model = Model::load(&path)?;
    let backend = model.backend();
    if backend.to_lowercase().starts_with("cpu") {
        return Err("no GPU available".into());
    }
    let mut session = model.session()?;
    // The first run at each new length is slow (shaders, buffers), so run quiet
    // noise at dictation lengths before accepting audio.
    for seconds in [1, 2, 3, 4, 6, 8, 11, 15] {
        let mut seed = 1u32;
        let noise: Vec<f32> = (0..seconds * 16_000)
            .map(|_| {
                seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                (seed >> 16) as f32 / 65_536.0 * 0.002 - 0.001
            })
            .collect();
        session.run(&noise, &RunOptions::default())?;
    }
    let session = Arc::new(Mutex::new(session));
    let listener = TcpListener::bind(("127.0.0.1", port))?;
    eprintln!("Backend: {backend}");
    eprintln!("Listening on: {port}");
    for stream in listener.incoming().flatten() {
        let session = Arc::clone(&session);
        std::thread::spawn(move || {
            if let Err(e) = serve(stream, &session) {
                let message = e.to_string();
                if !message.to_lowercase().contains("clos") {
                    eprintln!("connection error: {message}");
                }
            }
        });
    }
    Ok(())
}
