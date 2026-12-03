use cef::*;
use std::{
    cell::Cell,
    path::{Component, PathBuf},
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

fn resource(url: &str) -> (Vec<u8>, String, i32) {
    let Some(tail) = url.strip_prefix("inertial://") else {
        return (Vec::new(), "text/plain".into(), 400);
    };
    let path = tail.split(['?', '#']).next().unwrap_or("");
    let path = if path == "taskmanager" || path == "taskmanager/" {
        "taskmanager.html"
    } else {
        path.strip_prefix("ui/").unwrap_or("")
    };
    let path = if path.is_empty() { "index.html" } else { path };
    let mut decoded = Vec::new();
    let bytes = path.as_bytes();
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
    let path = PathBuf::from(String::from_utf8_lossy(&decoded).as_ref());
    if path
        .components()
        .any(|c| !matches!(c, Component::Normal(_)))
        || decoded.contains(&0)
    {
        return (b"Forbidden".to_vec(), "text/plain".into(), 403);
    }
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
    match std::fs::read(root().join(&path)) {
        Ok(bytes) => (bytes, mime.into(), 200),
        Err(_) if path == PathBuf::from("index.html") || path == PathBuf::from("taskmanager.html") => (br#"<!doctype html><meta charset="utf-8"><title>Inertial</title><style>body{margin:0;background:#12131a;color:#ddd;font:15px system-ui}aside{width:240px;padding:24px;box-sizing:border-box}h1{font-size:20px}</style><aside><h1>Inertial</h1><p>UI not built</p></aside><script>window.__inertialEmit=(e,d)=>{if(e==='state')document.title='Inertial'};addEventListener('DOMContentLoaded',()=>{if(window.cefQuery)cefQuery({request:JSON.stringify({cmd:'ui.layout',sidebarWidth:240,compact:false,contentRect:{x:240,y:0,width:innerWidth-240,height:innerHeight}}),onSuccess:()=>{},onFailure:()=>{}})});</script>"#.to_vec(), "text/html".into(), 200),
        Err(_) => (b"Not found".to_vec(), "text/plain".into(), 404),
    }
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
    fn malformed_percent_sequences_do_not_panic() {
        assert_eq!(super::resource("inertial://ui/%aé.js").2, 404);
        assert_eq!(super::resource("inertial://ui/é%.js").2, 404);
    }
}
