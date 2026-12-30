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
#[cfg(not(any(target_os = "macos", target_os = "windows")))]
pub fn reason(_: String, _: String) -> Result<Reply, String> {
    Err("On-device reasoning provider unavailable; local DAW commands remain available".into())
}

// Windows works with an already-running local Ollama inference service only. No
// download, account, remote endpoint, secret, proxy, or automatic model install.
#[cfg(any(target_os = "windows", test))]
mod windows_local {
    use super::Reply;
    use serde_json::{json, Value};
    use std::{io::Read, time::Duration};

    fn local_model(tags: &Value, preferred: Option<&str>) -> Option<String> {
        let eligible = |m: &&Value| {
            let name = m["name"].as_str().unwrap_or_default().to_ascii_lowercase();
            !name.is_empty()
                && name.len() <= 160
                && !name.contains("cloud")
                && !name.contains("embed")
                && !name.contains("rerank")
                && m["size"].as_u64().unwrap_or(0) > 100_000_000
                && m["details"]["format"].as_str() == Some("gguf")
                && m["remote_model"].as_str().unwrap_or("").is_empty()
                && m["remote_host"].as_str().unwrap_or("").is_empty()
        };
        let candidates = tags["models"].as_array()?;
        let selected = match preferred {
            Some(name) => candidates.iter().filter(eligible).find(|m| m["name"].as_str() == Some(name)),
            None => candidates.iter().filter(eligible).min_by_key(|m| m["size"].as_u64().unwrap_or(u64::MAX)),
        }?;
        selected["name"].as_str().map(str::to_string)
    }

    fn bounded_json(mut response: ureq::http::Response<ureq::Body>) -> Result<Value, String> {
        let mut bytes = Vec::new();
        response
            .body_mut()
            .with_config()
            .limit(262_144)
            .reader()
            .read_to_end(&mut bytes)
            .map_err(|_| "Local model response exceeded its budget")?;
        serde_json::from_slice(&bytes).map_err(|_| "Local reasoning service returned invalid JSON".into())
    }

    #[cfg_attr(not(target_os = "windows"), allow(dead_code))]
    pub(super) fn reason(instructions: String, prompt: String) -> Result<Reply, String> {
        static LOCK: parking_lot::Mutex<()> = parking_lot::Mutex::new(());
        let _one = LOCK.try_lock().ok_or("Studio engineer is already thinking")?;
        if instructions.len() > 60_000 || prompt.len() > 25_000 {
            return Err("Assistant context exceeds the local model budget".into());
        }
        let agent: ureq::Agent = ureq::Agent::config_builder()
            .proxy(None)
            .max_redirects(0)
            .max_redirects_will_error(true)
            .timeout_connect(Some(Duration::from_secs(2)))
            .timeout_global(Some(Duration::from_secs(65)))
            .build()
            .into();
        let tags = agent.get("http://127.0.0.1:11434/api/tags").call()
            .map_err(|_| "No local reasoning service is running. Direct commands work without a model; optional local Ollama support requires an installed text model.")?;
        let tags = bounded_json(tags)?;
        let preferred = std::env::var("STINSTUDIO_LOCAL_MODEL").ok();
        let model =
            local_model(&tags, preferred.as_deref()).ok_or("No installed local text model was found; cloud models are not used.")?;
        let payload = json!({
            "model": model, "stream": false, "keep_alive": 0,
            "messages": [{"role": "system", "content": instructions}, {"role":"user","content":prompt}],
            "format": {"type":"object","properties":{"answer":{"type":"string"},"actions":{"type":"array","items":{"type":"string"}}},"required":["answer","actions"],"additionalProperties":false},
            "options":{"temperature":0.1,"num_ctx":8192,"num_predict":1024}
        });
        let response = agent
            .post("http://127.0.0.1:11434/api/chat")
            .header("Content-Type", "application/json")
            .send(payload.to_string())
            .map_err(|_| "Local reasoning failed or timed out")?;
        let json = bounded_json(response)?;
        let content = json["message"]["content"].as_str().ok_or("Local model returned no answer")?;
        let reply: Reply = serde_json::from_str(content).map_err(|_| "The local model returned an invalid plan")?;
        if reply.answer.len() > 20_000 || reply.actions.len() > 20 || reply.actions.iter().any(|s| s.len() > 20_000) {
            return Err("Local plan exceeded its limits".into());
        }
        Ok(reply)
    }

    #[test]
    fn only_existing_local_text_models_are_eligible() {
        let tags = json!({"models":[
            {"name":"remote:cloud","size":9_000_000_000u64,"details":{"format":"gguf"}},
            {"name":"alias","size":9_000_000_000u64,"remote_model":"cloud","details":{"format":"gguf"}},
            {"name":"embed","size":1_000_000_000u64,"details":{"format":"gguf"}},
            {"name":"qwen:small","size":2_000_000_000u64,"details":{"format":"gguf"}},
            {"name":"llama:large","size":3_000_000_000u64,"details":{"format":"gguf"}}
        ]});
        assert_eq!(local_model(&tags, None).as_deref(), Some("qwen:small"));
        assert_eq!(local_model(&tags, Some("llama:large")).as_deref(), Some("llama:large"));
        assert_eq!(local_model(&tags, Some("remote:cloud")), None);
        assert_eq!(local_model(&tags, Some("alias")), None);
    }
}
#[cfg(target_os = "windows")]
pub fn reason(instructions: String, prompt: String) -> Result<Reply, String> {
    windows_local::reason(instructions, prompt)
}
