use serde::{Deserialize, Serialize};
use std::collections::VecDeque;

pub const NEWTAB_URL: &str = "inertial://newtab";
pub const SLEEPING_PREFIX: &str = "inertial://ui/pages/sleeping.html";
pub const ERROR_PREFIX: &str = "inertial://ui/pages/error.html";
pub const MAX_AGENT_COMMANDS: usize = 50;

pub fn encode_query_component(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for byte in input.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b'~') {
            out.push(byte as char);
        } else {
            out.push('%');
            let hex = |n: u8| match n {
                0..=9 => (b'0' + n) as char,
                _ => (b'A' + n - 10) as char,
            };
            out.push(hex(byte >> 4));
            out.push(hex(byte & 0x0f));
        }
    }
    out
}

pub fn decode_query_component(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'+' {
            out.push(b' ');
            i += 1;
        } else if bytes[i] == b'%' && i + 2 < bytes.len() {
            let hex = |b: u8| match b {
                b'0'..=b'9' => Some(b - b'0'),
                b'a'..=b'f' => Some(b - b'a' + 10),
                b'A'..=b'F' => Some(b - b'A' + 10),
                _ => None,
            };
            if let (Some(hi), Some(lo)) = (hex(bytes[i + 1]), hex(bytes[i + 2])) {
                out.push((hi << 4) | lo);
                i += 3;
                continue;
            }
            out.push(bytes[i]);
            i += 1;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

pub fn sleeping_url(url: &str, title: &str, favicon: &str, id: &str) -> String {
    format!(
        "{SLEEPING_PREFIX}?url={}&title={}&favicon={}&id={}",
        encode_query_component(url),
        encode_query_component(title),
        encode_query_component(favicon),
        encode_query_component(id),
    )
}

pub fn error_url(code: &str, url: &str, id: &str) -> String {
    format!(
        "{ERROR_PREFIX}?code={}&url={}&id={}",
        encode_query_component(code),
        encode_query_component(url),
        encode_query_component(id),
    )
}

fn path_without_query(url: &str) -> &str {
    url.split(['?', '#']).next().unwrap_or("")
}

pub fn is_sleeping_url(url: &str) -> bool {
    let base = path_without_query(url);
    base.eq_ignore_ascii_case(SLEEPING_PREFIX)
        || base.eq_ignore_ascii_case("inertial://sleeping")
        || base.eq_ignore_ascii_case("inertial://sleeping/")
        || base.eq_ignore_ascii_case("inertial://pages/sleeping.html")
}

pub fn is_error_url(url: &str) -> bool {
    let base = path_without_query(url);
    base.eq_ignore_ascii_case(ERROR_PREFIX)
        || base.eq_ignore_ascii_case("inertial://error")
        || base.eq_ignore_ascii_case("inertial://error/")
        || base.eq_ignore_ascii_case("inertial://pages/error.html")
}

pub fn is_transient_url(url: &str) -> bool {
    is_sleeping_url(url) || is_error_url(url)
}

pub fn query_param(url: &str, key: &str) -> Option<String> {
    let (_, query) = url.split_once('?')?;
    let query = query.split('#').next().unwrap_or(query);
    for pair in query.split('&') {
        let (k, v) = pair.split_once('=').unwrap_or((pair, ""));
        if k == key {
            return Some(decode_query_component(v));
        }
    }
    None
}

pub fn sanitize_saved_url(url: &str) -> String {
    if is_transient_url(url) {
        query_param(url, "url")
            .filter(|orig| !orig.is_empty() && !is_transient_url(orig))
            .unwrap_or_else(|| NEWTAB_URL.to_owned())
    } else {
        url.to_owned()
    }
}

pub fn should_show_error(error_code: i32, failed_url: &str) -> bool {
    error_code != -3 && !failed_url.is_empty() && !is_error_url(failed_url)
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct AgentCommandEntry {
    pub ts: u64,
    pub cmd: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tab: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ok: Option<bool>,
}

#[derive(Default, Clone, Debug)]
pub struct CommandLog {
    entries: VecDeque<AgentCommandEntry>,
}

impl CommandLog {
    pub fn push(&mut self, entry: AgentCommandEntry) {
        if self.entries.len() == MAX_AGENT_COMMANDS {
            self.entries.pop_front();
        }
        self.entries.push_back(entry);
    }

    pub fn entries(&self) -> Vec<AgentCommandEntry> {
        self.entries.iter().cloned().collect()
    }

    #[cfg(test)]
    pub fn len(&self) -> usize {
        self.entries.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sleeping_and_error_urls_roundtrip_and_sanitize() {
        let orig = "https://example.com/search?q=a&b=1#top";
        let sleeping = sleeping_url(
            orig,
            "Example & More",
            "https://example.com/fav.ico",
            "tab-1",
        );
        assert!(is_sleeping_url(&sleeping));
        assert!(is_transient_url(&sleeping));
        assert!(!is_error_url(&sleeping));
        assert_eq!(query_param(&sleeping, "url").as_deref(), Some(orig));
        assert_eq!(
            query_param(&sleeping, "title").as_deref(),
            Some("Example & More")
        );
        assert_eq!(query_param(&sleeping, "id").as_deref(), Some("tab-1"));
        assert_eq!(sanitize_saved_url(&sleeping), orig);

        let err = error_url("-106", orig, "tab-1");
        assert!(is_error_url(&err));
        assert!(is_transient_url(&err));
        assert!(!is_sleeping_url(&err));
        assert_eq!(query_param(&err, "code").as_deref(), Some("-106"));
        assert_eq!(query_param(&err, "url").as_deref(), Some(orig));
        assert_eq!(sanitize_saved_url(&err), orig);

        assert!(!is_transient_url("https://example.com"));
        assert!(!is_transient_url(NEWTAB_URL));
        assert_eq!(
            sanitize_saved_url("https://example.com"),
            "https://example.com"
        );
        assert_eq!(sanitize_saved_url("inertial://sleeping?id=t1"), NEWTAB_URL);
    }

    #[test]
    fn error_filter_skips_aborted_and_nested_error_pages() {
        assert!(!should_show_error(-3, "https://example.com"));
        assert!(!should_show_error(-106, ""));
        assert!(!should_show_error(
            -106,
            &error_url("-106", "https://example.com", "t1")
        ));
        assert!(should_show_error(-106, "https://example.com"));
        assert!(should_show_error(-105, "https://bad.invalid"));
        assert!(should_show_error(-202, "https://expired.badssl.com"));
    }

    #[test]
    fn command_log_keeps_last_50_entries_in_order() {
        let mut log = CommandLog::default();
        for i in 0..75u64 {
            log.push(AgentCommandEntry {
                ts: 1000 + i,
                cmd: format!("cmd-{i}"),
                tab: (i % 2 == 0).then(|| format!("tab-{i}")),
                ok: Some(i % 3 != 0),
            });
        }
        assert_eq!(log.len(), 50);
        let items = log.entries();
        assert_eq!(items.len(), 50);
        assert_eq!(items.first().unwrap().cmd, "cmd-25");
        assert_eq!(items.last().unwrap().cmd, "cmd-74");
        assert_eq!(items.last().unwrap().tab.as_deref(), Some("tab-74"));
        let serialized = serde_json::to_value(&items[0]).unwrap();
        assert!(serialized.get("tab").is_none());
        assert_eq!(serialized["ok"], true);
    }
}
