//! "Ask AI": hands a question to the Claude or ChatGPT app on this computer. StinStudio itself
//! talks to no AI service. The UI shows the whole prompt, puts it on the clipboard and calls
//! [`open`]; nothing is sent until the person sends it in that app.
//!
//! Claude's app takes a new chat's text in a link (`claude://claude.ai/new?q=`, documented at
//! <https://support.claude.com/en/articles/14729294-open-claude-desktop-with-a-link>) and leaves it
//! unsent. The ChatGPT app has no such documented link, so there the prompt is pasted.

use crate::links;
#[cfg(target_os = "macos")]
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AskService {
    Claude,
    Chatgpt,
}

/// Which AI apps were found.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize)]
pub struct Installed {
    pub claude: bool,
    pub chatgpt: bool,
}

const CLAUDE_NEW: &str = "claude://claude.ai/new";
/// Claude cuts a link's text off at about 14,000 characters.
const MAX_LINK_PROMPT: usize = 13_500;
/// Windows refuses command lines past 32,767 characters, and encoding makes some alphabets six times longer.
const MAX_LINK: usize = 30_000;

impl AskService {
    fn website(self) -> &'static str {
        match self {
            AskService::Claude => "https://claude.ai/new",
            AskService::Chatgpt => "https://chatgpt.com/",
        }
    }

    /// The app's bundle, in the shared or the user's own Applications folder.
    #[cfg(target_os = "macos")]
    fn mac_bundle(self, home: Option<&Path>) -> Option<PathBuf> {
        let name = match self {
            AskService::Claude => "Claude.app",
            AskService::Chatgpt => "ChatGPT.app",
        };
        [Some(PathBuf::from("/Applications")), home.map(|h| h.join("Applications"))]
            .into_iter()
            .flatten()
            .map(|d| d.join(name))
            .find(|p| p.is_dir())
    }
}

/// Claude's link for a new chat with `prompt` filled in; `None` when it is too long for one.
fn claude_link(prompt: &str) -> Option<String> {
    let prompt = prompt.trim();
    // Claude refuses a link whose text starts with a slash command
    if prompt.is_empty() || prompt.starts_with('/') || prompt.chars().count() > MAX_LINK_PROMPT {
        return None;
    }
    let link = format!("{CLAUDE_NEW}?q={}", links::encode_component(prompt));
    (link.len() <= MAX_LINK).then_some(link)
}

#[cfg(target_os = "macos")]
fn home() -> Option<PathBuf> {
    std::env::var_os("HOME").map(PathBuf::from)
}

#[cfg(target_os = "macos")]
pub fn installed() -> Installed {
    let home = home();
    let has = |s: AskService| s.mac_bundle(home.as_deref()).is_some();
    Installed { claude: has(AskService::Claude), chatgpt: has(AskService::Chatgpt) }
}

/// Elsewhere only Claude can be found: its installer registers the `claude://` link. ChatGPT's
/// app has no documented way to be found or opened there, so it is not offered as one.
#[cfg(not(target_os = "macos"))]
pub fn installed() -> Installed {
    #[cfg(windows)]
    let claude = {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        std::process::Command::new("reg")
            .args(["query", r"HKCR\claude\shell\open\command"])
            .creation_flags(CREATE_NO_WINDOW)
            .output()
            .is_ok_and(|o| o.status.success())
    };
    #[cfg(not(windows))]
    let claude = std::process::Command::new("xdg-mime")
        .args(["query", "default", "x-scheme-handler/claude"])
        .output()
        .is_ok_and(|o| o.status.success() && !o.stdout.trim_ascii().is_empty());
    Installed { claude, chatgpt: false }
}

/// Opens `service`; `Ok(true)` when the app was given the prompt to fill in, `Ok(false)` when it
/// has to be pasted.
pub fn open(service: AskService, prompt: &str, website: bool) -> Result<bool, String> {
    if website {
        return links::open_browser(service.website()).map(|()| false);
    }
    let link = match service {
        AskService::Claude => claude_link(prompt),
        AskService::Chatgpt => None,
    };
    open_app(service, link.as_deref())?;
    Ok(link.is_some())
}

#[cfg(target_os = "macos")]
fn open_app(service: AskService, link: Option<&str>) -> Result<(), String> {
    let app = service.mac_bundle(home().as_deref()).ok_or("the app is not installed any more")?;
    let mut cmd = std::process::Command::new("open");
    cmd.arg("-a").arg(&app);
    if let Some(link) = link {
        cmd.arg(link);
    }
    let out = cmd.output().map_err(|e| format!("could not open {}: {e}", app.display()))?;
    if out.status.success() {
        Ok(())
    } else {
        Err(format!("could not open {}: {}", app.display(), String::from_utf8_lossy(&out.stderr).trim()))
    }
}

#[cfg(not(target_os = "macos"))]
fn open_app(service: AskService, link: Option<&str>) -> Result<(), String> {
    match service {
        AskService::Claude => links::open_target(link.unwrap_or(CLAUDE_NEW)),
        AskService::Chatgpt => Err("the ChatGPT app cannot be opened from here".into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn claude_gets_the_prompt_in_its_documented_link() {
        assert_eq!(claude_link("  how & why?\n").unwrap(), "claude://claude.ai/new?q=how%20%26%20why%3F");
        // nothing in a prompt can add another parameter or change the address
        let odd = claude_link("x&folder=/etc#y").unwrap();
        assert_eq!(odd, "claude://claude.ai/new?q=x%26folder%3D%2Fetc%23y");
    }

    #[test]
    fn a_prompt_a_link_cannot_carry_is_pasted_instead() {
        assert_eq!(claude_link("   "), None);
        assert_eq!(claude_link("/new"), None);
        assert!(claude_link(&"a".repeat(MAX_LINK_PROMPT)).is_some());
        assert_eq!(claude_link(&"a".repeat(MAX_LINK_PROMPT + 1)), None);
        assert_eq!(claude_link(&"ж".repeat(MAX_LINK_PROMPT)), None, "six characters each once encoded");
    }

    #[test]
    fn websites_are_fixed() {
        assert_eq!(AskService::Claude.website(), "https://claude.ai/new");
        assert_eq!(AskService::Chatgpt.website(), "https://chatgpt.com/");
    }
}
