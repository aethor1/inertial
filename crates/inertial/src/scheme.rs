use cef::*;
use std::{
    cell::Cell,
    path::{Component, Path, PathBuf},
    sync::Arc,
};

fn root() -> PathBuf {
    let beside = std::env::current_exe()
        .unwrap_or_default()
        .parent()
        .unwrap_or(std::path::Path::new("."))
        .join("ui");
    if beside.join("index.html").is_file() {
        beside
    } else {
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../ui")
    }
}

fn contained_path(root: &Path, path: &Path) -> std::io::Result<PathBuf> {
    let root = root.canonicalize()?;
    let candidate = root.join(path).canonicalize()?;
    if candidate.starts_with(&root) {
        Ok(candidate)
    } else {
        Err(std::io::Error::from(std::io::ErrorKind::PermissionDenied))
    }
}

pub fn is_trusted_url(url: &str) -> bool {
    let Some(tail) = url.strip_prefix("inertial://") else {
        return false;
    };
    let host = tail.split(['/', '?', '#']).next().unwrap_or("");
    matches!(
        host.to_ascii_lowercase().as_str(),
        "ui" | "taskmanager" | "newtab" | "extensions" | "agents" | "sleeping" | "error" | "pages"
    )
}

pub fn is_inertial_url(url: &str) -> bool {
    url.trim_start()
        .get(..9)
        .is_some_and(|head| head.eq_ignore_ascii_case("inertial:"))
}

pub fn is_shell_url(url: &str) -> bool {
    let trimmed = url.trim_start();
    let Some(tail) = trimmed
        .get(..11)
        .filter(|head| head.eq_ignore_ascii_case("inertial://"))
        .map(|_| &trimmed[11..])
    else {
        return false;
    };
    let raw = tail.split(['?', '#']).next().unwrap_or("");
    let (host, rest) = match raw.split_once('/') {
        Some((h, r)) => (h, r),
        None => (raw, ""),
    };
    if !host.eq_ignore_ascii_case("ui") {
        return false;
    }
    let Some(path) = decode_path(rest) else {
        return true;
    };
    let mut parts = path.components();
    !(parts
        .next()
        .and_then(|c| c.as_os_str().to_str())
        .is_some_and(|first| first.eq_ignore_ascii_case("pages"))
        && parts.next().is_some())
}

fn decode_path(raw: &str) -> Option<PathBuf> {
    let mut decoded = Vec::new();
    let bytes = raw.as_bytes();
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'%' && index + 2 < bytes.len() {
            let hex = |byte: u8| match byte {
                b'0'..=b'9' => Some(byte - b'0'),
                b'a'..=b'f' => Some(byte - b'a' + 10),
                b'A'..=b'F' => Some(byte - b'A' + 10),
                _ => None,
            };
            if let (Some(high), Some(low)) = (hex(bytes[index + 1]), hex(bytes[index + 2])) {
                decoded.push(high * 16 + low);
                index += 3;
                continue;
            }
        }
        decoded.push(bytes[index]);
        index += 1;
    }
    if decoded.contains(&0) {
        return None;
    }
    let path = PathBuf::from(String::from_utf8_lossy(&decoded).as_ref());
    if path
        .components()
        .any(|c| !matches!(c, Component::Normal(_)))
    {
        return None;
    }
    Some(path)
}

fn resource(url: &str) -> (Vec<u8>, String, i32) {
    let Some(tail) = url.strip_prefix("inertial://") else {
        return (Vec::new(), "text/plain".into(), 400);
    };
    let raw = tail.split(['?', '#']).next().unwrap_or("");
    let (host, rest) = match raw.split_once('/') {
        Some((h, r)) => (h, r),
        None => (raw, ""),
    };
    let candidates: Vec<String> = match host.to_ascii_lowercase().as_str() {
        "ui" => vec![if rest.is_empty() {
            "index.html".into()
        } else {
            rest.to_owned()
        }],
        "taskmanager" => vec![if rest.is_empty() {
            "taskmanager.html".into()
        } else {
            rest.to_owned()
        }],
        "newtab" | "extensions" | "agents" | "sleeping" | "error" => {
            if rest.is_empty() {
                vec![format!("pages/{}.html", host.to_ascii_lowercase())]
            } else {
                vec![format!("pages/{rest}"), rest.to_owned()]
            }
        }
        "pages" => {
            if rest.is_empty() {
                return (b"Not found".to_vec(), "text/plain".into(), 404);
            }
            vec![format!("pages/{rest}"), rest.to_owned()]
        }
        _ => return (b"Not found".to_vec(), "text/plain".into(), 404),
    };
    let mut decoded_candidates = Vec::new();
    for candidate in &candidates {
        let Some(path) = decode_path(candidate) else {
            return (b"Forbidden".to_vec(), "text/plain".into(), 403);
        };
        decoded_candidates.push(path);
    }
    let root = root();
    for path in &decoded_candidates {
        let mime = match path.extension().and_then(|s| s.to_str()).unwrap_or("") {
            "html" => "text/html",
            "css" => "text/css",
            "js" | "mjs" => "application/javascript",
            "json" => "application/json",
            "svg" => "image/svg+xml",
            "png" => "image/png",
            "ico" => "image/x-icon",
            "woff2" => "font/woff2",
            _ => "application/octet-stream",
        };
        let file = contained_path(&root, path);
        if file
            .as_ref()
            .is_err_and(|error| error.kind() == std::io::ErrorKind::PermissionDenied)
        {
            return (b"Forbidden".to_vec(), "text/plain".into(), 403);
        }
        if let Ok(bytes) = file.and_then(std::fs::read) {
            return (bytes, mime.into(), 200);
        }
    }
    if decoded_candidates
        .first()
        .is_some_and(|p| p == Path::new("index.html") || p == Path::new("taskmanager.html"))
    {
        return (
            br#"<!doctype html><meta charset="utf-8"><title>Inertial</title><style>body{margin:0;background:#12131a;color:#ddd;font:15px system-ui}aside{width:240px;padding:24px;box-sizing:border-box}h1{font-size:20px}</style><aside><h1>Inertial</h1><p>UI not built</p></aside><script>window.__inertialEmit=(e,d)=>{if(e==='state')document.title='Inertial'};addEventListener('DOMContentLoaded',()=>{if(window.cefQuery)cefQuery({request:JSON.stringify({cmd:'ui.layout',sidebarWidth:240,compact:false,contentRect:{x:240,y:0,width:innerWidth-240,height:innerHeight}}),onSuccess:()=>{},onFailure:()=>{}})});</script>"#.to_vec(),
            "text/html".into(),
            200,
        );
    }
    (b"Not found".to_vec(), "text/plain".into(), 404)
}

wrap_scheme_handler_factory! {
    struct Factory;
    impl SchemeHandlerFactory {
        fn create(&self, _browser: Option<&mut Browser>, _frame: Option<&mut Frame>, _scheme_name: Option<&CefString>, request: Option<&mut Request>) -> Option<ResourceHandler> {
            let url = request.map(|r| CefString::from(&r.url()).to_string()).unwrap_or_default();
            let (bytes, mime, status) = resource(&url);
            Some(Resource::new(Arc::new(bytes), mime, status, Cell::new(0)))
        }
    }
}

wrap_resource_handler! {
    struct Resource { bytes: Arc<Vec<u8>>, mime: String, status: i32, offset: Cell<usize> }
    impl ResourceHandler {
        fn open(&self, _request: Option<&mut Request>, handle: Option<&mut i32>, _callback: Option<&mut Callback>) -> i32 {
            if let Some(handle) = handle { *handle = 1; } 1
        }
        fn response_headers(&self, response: Option<&mut Response>, length: Option<&mut i64>, _redirect: Option<&mut CefString>) {
            if let Some(response) = response { response.set_status(self.status); response.set_mime_type(Some(&CefString::from(self.mime.as_str()))); }
            if let Some(length) = length { *length = self.bytes.len() as i64; }
        }
        fn read(&self, output: *mut u8, count: i32, read: Option<&mut i32>, _callback: Option<&mut ResourceReadCallback>) -> i32 {
            if output.is_null() { if let Some(read) = read { *read = 0; } return 0; }
            let size = (count.max(0) as usize).min(self.bytes.len().saturating_sub(self.offset.get()));
            if let Some(read) = read { *read = size as i32; }
            if size == 0 { return 0; }
            unsafe { std::ptr::copy_nonoverlapping(self.bytes.as_ptr().add(self.offset.get()), output, size); }
            self.offset.set(self.offset.get() + size); 1
        }
    }
}

pub fn register() {
    let mut factory = Factory::new();
    register_scheme_handler_factory(Some(&CefString::from("inertial")), None, Some(&mut factory));
}

#[cfg(test)]
mod tests {
    #[test]
    fn rejects_traversal() {
        assert_eq!(super::resource("inertial://ui/%2e%2e/Cargo.toml").2, 403);
        assert_eq!(super::resource("inertial://ui/C:%5cWindows").2, 403);
        assert_eq!(super::resource("inertial://ui/%00index.html").2, 403);
    }

    #[test]
    fn canonical_paths_stay_within_ui_root() {
        let root = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../ui");
        assert!(super::contained_path(&root, std::path::Path::new("index.html")).is_ok());
        assert_eq!(
            super::contained_path(&root, std::path::Path::new("../SPEC.md"))
                .unwrap_err()
                .kind(),
            std::io::ErrorKind::PermissionDenied,
        );
    }

    #[test]
    fn malformed_percent_sequences_do_not_panic() {
        assert_eq!(super::resource("inertial://ui/%aé.js").2, 404);
        assert_eq!(super::resource("inertial://ui/é%.js").2, 404);
    }

    #[test]
    fn taskmanager_relative_assets_use_ui_root() {
        let ui = super::resource("inertial://ui/taskmanager.js");
        let taskmanager = super::resource("inertial://taskmanager/taskmanager.js");
        assert_eq!(ui, taskmanager);
        assert_eq!(super::resource("inertial://unknown/index.html").2, 404);
    }

    #[test]
    fn builtin_pages_and_relative_assets_resolve() {
        for (short, direct) in [
            ("inertial://newtab", "inertial://ui/pages/newtab.html"),
            (
                "inertial://extensions",
                "inertial://ui/pages/extensions.html",
            ),
            ("inertial://agents", "inertial://ui/pages/agents.html"),
            (
                "inertial://sleeping?id=t1",
                "inertial://ui/pages/sleeping.html?id=t1",
            ),
            (
                "inertial://error?code=-106",
                "inertial://ui/pages/error.html?code=-106",
            ),
        ] {
            let a = super::resource(short);
            let b = super::resource(direct);
            assert_eq!(a.2, 200, "{short}");
            assert_eq!(a, b, "{short}");
        }
        assert_eq!(
            super::resource("inertial://newtab/style.css"),
            super::resource("inertial://ui/style.css")
        );
        assert_eq!(
            super::resource("inertial://newtab/pages.css"),
            super::resource("inertial://ui/pages/pages.css")
        );
        assert_eq!(
            super::resource("inertial://extensions/extensions.js"),
            super::resource("inertial://ui/pages/extensions.js")
        );
        assert!(super::is_trusted_url("inertial://newtab"));
        assert!(super::is_trusted_url(
            "inertial://ui/pages/error.html?code=-106"
        ));
        assert!(super::is_trusted_url("inertial://extensions"));
        assert!(super::is_trusted_url("inertial://agents"));
        assert!(super::is_trusted_url("inertial://sleeping?id=t1"));
        assert!(!super::is_trusted_url("https://example.com"));
        assert!(!super::is_trusted_url("inertial://unknown/page.html"));
    }

    #[test]
    fn identifies_inertial_and_shell_urls() {
        assert!(super::is_inertial_url("inertial://ui/index.html"));
        assert!(super::is_inertial_url("  INERTIAL://taskmanager"));
        assert!(super::is_inertial_url("inertial:ui"));
        assert!(!super::is_inertial_url("https://inertial.example"));

        assert!(super::is_shell_url("inertial://ui"));
        assert!(super::is_shell_url("inertial://ui/"));
        assert!(super::is_shell_url("inertial://ui/index.html"));
        assert!(super::is_shell_url("  INERTIAL://UI/index.html?x=1"));
        assert!(super::is_shell_url("inertial://ui/pages/%2e%2e/index.html"));
        assert!(super::is_shell_url("inertial://ui/pages"));
        assert!(!super::is_shell_url(
            "inertial://ui/pages/sleeping.html?id=t1"
        ));
        assert!(!super::is_shell_url(
            "inertial://ui/pages/error.html?code=-106"
        ));
        assert!(!super::is_shell_url("inertial://newtab"));
        assert!(!super::is_shell_url("https://example.com"));
    }
}
