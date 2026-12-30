//! A zero-network local reasoning provider. The helper returns suggestions only;
//! the UI resolves every action against StinStudio's actual tools and previews edits.
use serde::{Deserialize, Serialize};
#[derive(Serialize, Deserialize)]
pub struct Reply {
    pub answer: String,
    pub actions: Vec<String>,
}

#[cfg(target_os = "macos")]
pub fn reason(instructions: String, prompt: String) -> Result<Reply, String> {
    use std::{
        io::{Read, Write},
        os::unix::fs::PermissionsExt,
        process::{Command, Stdio},
        time::{Duration, Instant},
    };
    static LOCK: parking_lot::Mutex<()> = parking_lot::Mutex::new(());
    let _one = LOCK.try_lock().ok_or("Studio engineer is already thinking")?;
    let bytes = include_bytes!(concat!(env!("OUT_DIR"), "/studio-assistant-local"));
    if bytes.is_empty() {
        return Err("On-device language model not included in this build".into());
    }
    if instructions.len() > 60_000 || prompt.len() > 25_000 {
        return Err("Assistant context exceeds the local model budget".into());
    }
    let temp = tempfile::tempdir().map_err(|e| e.to_string())?;
    let binary = temp.path().join("studio-assistant-local");
    std::fs::write(&binary, bytes).map_err(|e| e.to_string())?;
    std::fs::set_permissions(&binary, std::fs::Permissions::from_mode(0o700)).map_err(|e| e.to_string())?;
    let mut child = Command::new("/usr/bin/nice")
        .arg("-n")
        .arg("10")
        .arg(&binary)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| e.to_string())?;
    let mut input = child.stdin.take().ok_or("Assistant input unavailable")?;
    let payload = serde_json::json!({"instructions":instructions,"prompt":prompt});
    if let Err(e) = input.write_all(payload.to_string().as_bytes()) {
        let _ = child.kill();
        let _ = child.wait();
        return Err(e.to_string());
    }
    drop(input);
    let stdout = child.stdout.take().ok_or("Assistant output unavailable")?;
    let stderr = child.stderr.take().ok_or("Assistant diagnostics unavailable")?;
    let read = std::thread::spawn(move || {
        let mut out = Vec::new();
        stdout.take(131_072).read_to_end(&mut out).map(|_| out)
    });
    let err = std::thread::spawn(move || {
        let mut out = Vec::new();
        stderr.take(32_768).read_to_end(&mut out).map(|_| out)
    });
    let start = Instant::now();
    let status = loop {
        if let Some(status) = child.try_wait().map_err(|e| e.to_string())? {
            break status;
        }
        if start.elapsed() > Duration::from_secs(45) {
            let _ = child.kill();
            let _ = child.wait();
            return Err("Local assistant timed out".into());
        }
        std::thread::sleep(Duration::from_millis(30));
    };
    let out = read.join().map_err(|_| "Assistant reader stopped")?.map_err(|e| e.to_string())?;
    let diagnostic = err.join().map_err(|_| "Assistant diagnostics stopped")?.map_err(|e| e.to_string())?;
    if !status.success() {
        return Err(if diagnostic.is_empty() {
            "On-device model unavailable".into()
        } else {
            String::from_utf8_lossy(&diagnostic).chars().take(240).collect()
        });
    }
    serde_json::from_slice(&out).map_err(|_| "The local model returned an invalid plan".into())
}
#[cfg(not(target_os = "macos"))]
pub fn reason(_: String, _: String) -> Result<Reply, String> {
    Err("On-device reasoning provider unavailable; local DAW commands remain available".into())
}
