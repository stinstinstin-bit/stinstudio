//! Links StinStudio opens in the system browser. Every URL is built here from a fixed host and a
//! checked argument, so the UI can never make the app open an arbitrary address.

/// The project's page: what Help ▸ User guide opens in a build without the bundled guide.
/// `ui/src/lib/askLink.ts` has the same link.
pub const DOCS_URL: &str = "https://github.com/stinstinstin-bit/stinstudio#readme";
/// The source repository (Help ▸ About StinStudio ▸ Source code; release pages live under it).
/// `ui/src/lib/askLink.ts` has the same link.
pub const REPO_URL: &str = "https://github.com/stinstinstin-bit/stinstudio";

/// Percent-encodes everything but RFC 3986 unreserved characters (UTF-8 bytes, upper-case hex).
pub fn encode_component(s: &str) -> String {
    let mut out = String::with_capacity(s.len() * 3);
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'.' | b'_' | b'~') {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

/// The longest new-issue link StinStudio opens: GitHub refuses much longer ones, and a report past
/// it goes through the clipboard instead.
pub const MAX_ISSUE_URL: usize = 7000;

/// GitHub's "new issue" page of StinStudio's repository with `title` and `body` filled in. A body
/// too long for a link is replaced by `fallback` (which asks the user to paste the report).
pub fn new_issue_url(title: &str, body: &str, fallback: &str) -> String {
    let base = format!("{REPO_URL}/issues/new?title={}&body=", encode_component(title.trim()));
    let full = format!("{base}{}", encode_component(body));
    if full.len() <= MAX_ISSUE_URL {
        full
    } else {
        format!("{base}{}", encode_component(fallback))
    }
}

/// Opens an https `url` in the system browser. Callers build `url` from fixed hosts only.
pub fn open_browser(url: &str) -> Result<(), String> {
    debug_assert!(url.starts_with("https://"));
    open_target(url)
}

/// Opens a page that ships with the app in whatever shows web pages on this system.
pub fn open_file(page: &std::path::Path) -> Result<(), String> {
    open_target(&page.display().to_string())
}

/// Hands a link or a file to the system's opener. Never call it with text from outside the app.
pub(crate) fn open_target(url: &str) -> Result<(), String> {
    #[cfg(windows)]
    let mut cmd = {
        let mut c = std::process::Command::new("rundll32");
        c.args(["url.dll,FileProtocolHandler", url]);
        c
    };
    #[cfg(target_os = "macos")]
    let mut cmd = {
        let mut c = std::process::Command::new("open");
        c.arg(url);
        c
    };
    #[cfg(not(any(windows, target_os = "macos")))]
    let mut cmd = {
        let mut c = std::process::Command::new("xdg-open");
        c.arg(url);
        c
    };
    cmd.spawn().map(|_| ()).map_err(|e| format!("could not open {url}: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_new_issue_link_fills_title_and_body_and_falls_back_when_too_long() {
        let url = new_issue_url(" Crash: X ", "line 1\n`a&b`", "paste it");
        assert_eq!(url, format!("{REPO_URL}/issues/new?title=Crash%3A%20X&body=line%201%0A%60a%26b%60"));
        let long = "x".repeat(MAX_ISSUE_URL);
        let url = new_issue_url("t", &long, "paste it");
        assert!(url.ends_with("&body=paste%20it") && url.len() <= MAX_ISSUE_URL, "{url}");
    }

    #[test]
    fn encodes_everything_but_unreserved_characters() {
        assert_eq!(encode_component("a-z_0.9~"), "a-z_0.9~");
        assert_eq!(encode_component("jak dodać efekt?"), "jak%20doda%C4%87%20efekt%3F");
        assert_eq!(encode_component("a&b=c/d#e\n"), "a%26b%3Dc%2Fd%23e%0A");
        assert_eq!(encode_component("(x)!*'"), "%28x%29%21%2A%27");
    }

    #[test]
    fn fixed_links_are_https_on_their_own_hosts() {
        assert_eq!(REPO_URL, "https://github.com/stinstinstin-bit/stinstudio");
        assert!(DOCS_URL.starts_with(REPO_URL));
    }
}
