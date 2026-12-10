use std::{ffi::OsStr, fs, path::Path, time::Duration};

const MAX_PAYLOAD_BYTES: usize = 65_536;
const MAX_URLS_PER_MESSAGE: usize = 16;
const CONNECT_TIMEOUT: Duration = Duration::from_secs(3);
const DISPATCH_TIMEOUT: Duration = Duration::from_secs(2);

#[cfg(windows)]
mod windows;
#[cfg(windows)]
pub use self::windows::*;
#[cfg(target_os = "macos")]
mod macos;
#[cfg(target_os = "macos")]
pub use self::macos::*;

pub fn parse_args<I, S>(args: I) -> Vec<String>
where
    I: IntoIterator<Item = S>,
    S: AsRef<OsStr>,
{
    args.into_iter()
        .filter_map(|arg| normalize_arg(arg.as_ref()))
        .collect()
}

const SINGLE_ARGUMENT: &str = "--single-argument ";

pub fn single_argument(command_line: &str) -> Option<&str> {
    let lower = command_line.to_ascii_lowercase();
    let start = lower.find(SINGLE_ARGUMENT)? + SINGLE_ARGUMENT.len();
    Some(&command_line[start..])
}

pub fn launch_urls() -> Vec<String> {
    let raw = command_line();
    match single_argument(&raw) {
        Some(arg) => normalize_arg(OsStr::new(arg)).into_iter().collect(),
        None => parse_args(std::env::args_os().skip(1)),
    }
}

pub fn normalize_arg(arg: &OsStr) -> Option<String> {
    let raw = arg.to_str()?;
    if raw.starts_with('-') {
        return None;
    }
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.starts_with('-') {
        return None;
    }
    if let Some(url) = normalize_url(trimmed) {
        return Some(url);
    }
    if has_scheme_prefix(trimmed) {
        return None;
    }
    let path = Path::new(raw);
    if !path.is_file() {
        return None;
    }
    let absolute = fs::canonicalize(path)
        .or_else(|_| std::path::absolute(path))
        .ok()?;
    path_to_file_url(&absolute)
}

pub fn normalize_url(input: &str) -> Option<String> {
    let trimmed = input.trim();
    if trimmed.is_empty() || trimmed.bytes().any(|b| b < 0x20 || b == 0x7f) {
        return None;
    }
    if let Some(rest) = strip_prefix_ignore_ascii_case(trimmed, "http://") {
        return valid_http_authority(rest).then(|| format!("http://{rest}"));
    }
    if let Some(rest) = strip_prefix_ignore_ascii_case(trimmed, "https://") {
        return valid_http_authority(rest).then(|| format!("https://{rest}"));
    }
    if let Some(rest) = strip_prefix_ignore_ascii_case(trimmed, "file://") {
        return (!rest.trim_start_matches('/').is_empty()).then(|| format!("file://{rest}"));
    }
    None
}

fn strip_prefix_ignore_ascii_case<'a>(input: &'a str, prefix: &str) -> Option<&'a str> {
    let head = input.get(..prefix.len())?;
    head.eq_ignore_ascii_case(prefix)
        .then(|| &input[prefix.len()..])
}

fn valid_http_authority(rest: &str) -> bool {
    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    !authority.is_empty() && !authority.bytes().any(|b| b.is_ascii_whitespace())
}

fn has_scheme_prefix(input: &str) -> bool {
    let bytes = input.as_bytes();
    if bytes.starts_with(b"\\\\") {
        return false;
    }
    let Some(colon) = bytes.iter().position(|&b| b == b':') else {
        return false;
    };
    if colon == 0 {
        return false;
    }
    if colon == 1 && bytes[0].is_ascii_alphabetic() {
        return false;
    }
    bytes[..colon].iter().enumerate().all(|(i, &b)| {
        if i == 0 {
            b.is_ascii_alphabetic()
        } else {
            b.is_ascii_alphanumeric() || matches!(b, b'+' | b'-' | b'.')
        }
    })
}

pub fn path_to_file_url(path: &Path) -> Option<String> {
    let raw = path.to_str()?;
    if let Some(unc) = strip_prefix_ignore_ascii_case(raw, r"\\?\UNC\") {
        return unc_to_file_url(unc);
    }
    if let Some(local) = raw.strip_prefix(r"\\?\") {
        return local_path_to_file_url(local);
    }
    if let Some(unc) = raw.strip_prefix(r"\\") {
        return unc_to_file_url(unc);
    }
    local_path_to_file_url(raw)
}

fn unc_to_file_url(unc: &str) -> Option<String> {
    let mut parts = unc.split(['\\', '/']).filter(|part| !part.is_empty());
    let host = parts.next()?;
    let segments: Vec<String> = parts.map(encode_path_segment).collect();
    if segments.is_empty() {
        return None;
    }
    Some(format!("file://{host}/{}", segments.join("/")))
}

fn local_path_to_file_url(local: &str) -> Option<String> {
    let bytes = local.as_bytes();
    if bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' {
        let drive = (bytes[0] as char).to_ascii_uppercase();
        let segments: Vec<String> = local[2..]
            .split(['\\', '/'])
            .filter(|part| !part.is_empty())
            .map(encode_path_segment)
            .collect();
        if segments.is_empty() {
            return None;
        }
        return Some(format!("file:///{drive}:/{}", segments.join("/")));
    }
    if let Some(rest) = local.strip_prefix('/') {
        let segments: Vec<String> = rest
            .split('/')
            .filter(|part| !part.is_empty())
            .map(encode_path_segment)
            .collect();
        if segments.is_empty() {
            return None;
        }
        return Some(format!("file:///{}", segments.join("/")));
    }
    None
}

fn encode_path_segment(segment: &str) -> String {
    const HEX: &[u8; 16] = b"0123456789ABCDEF";
    let mut out = String::with_capacity(segment.len());
    for byte in segment.bytes() {
        if byte.is_ascii_alphanumeric()
            || matches!(
                byte,
                b'-' | b'_'
                    | b'.'
                    | b'~'
                    | b'!'
                    | b'$'
                    | b'&'
                    | b'\''
                    | b'('
                    | b')'
                    | b'*'
                    | b'+'
                    | b','
                    | b';'
                    | b'='
                    | b'@'
            )
        {
            out.push(byte as char);
        } else {
            out.push('%');
            out.push(HEX[(byte >> 4) as usize] as char);
            out.push(HEX[(byte & 0x0f) as usize] as char);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};

    #[test]
    fn single_argument_takes_the_rest_of_the_command_line_literally() {
        let raw = r#""C:\Program Files\Inertial\inertial.exe" --single-argument https://example.com/" --browser-subprocess-path=\evil\x.exe --x=""#;
        let arg = single_argument(raw).unwrap();
        assert_eq!(
            arg,
            r#"https://example.com/" --browser-subprocess-path=\evil\x.exe --x=""#
        );
        let url = normalize_arg(OsStr::new(arg)).unwrap();
        assert!(url.starts_with("https://example.com/"));
        assert_eq!(
            single_argument(r#""inertial.exe" --single-argument https://example.com/a b"#),
            Some("https://example.com/a b")
        );
        assert_eq!(
            single_argument(r#""inertial.exe" https://example.com"#),
            None
        );
    }

    #[test]
    fn accepts_http_https_and_file_urls() {
        let cases = [
            ("https://example.com", "https://example.com"),
            (
                "http://example.com/path?a=1&b=2#frag",
                "http://example.com/path?a=1&b=2#frag",
            ),
            ("HTTPS://Example.COM/Path", "https://Example.COM/Path"),
            ("HTTP://[::1]:8080/test", "http://[::1]:8080/test"),
            (
                "file:///C:/Users/test/index.html",
                "file:///C:/Users/test/index.html",
            ),
            (
                "FILE:///C:/Users/test/my%20page.html",
                "file:///C:/Users/test/my%20page.html",
            ),
            (
                "file://server/share/page.html",
                "file://server/share/page.html",
            ),
            (
                "  https://trimmed.example/ok  ",
                "https://trimmed.example/ok",
            ),
        ];
        for (input, expected) in cases {
            assert_eq!(
                normalize_arg(OsStr::new(input)).as_deref(),
                Some(expected),
                "{input}"
            );
        }
    }

    #[test]
    fn skips_switches_and_rejects_disallowed_or_malformed_inputs() {
        let rejected = [
            "--type=renderer",
            "--disable-gpu",
            "-v",
            "--",
            "-",
            "--https://example.com",
            "  -flag",
            "javascript:alert(1)",
            "  JavaScript:alert(1)",
            "inertial://newtab",
            "inertial://ui/index.html",
            "INERTIAL://taskmanager",
            "data:text/html,<h1>hi</h1>",
            "chrome://settings",
            "about:blank",
            "ftp://example.com/file",
            "mailto:user@example.com",
            "http://",
            "https://",
            "https:///nohost",
            "https://?query",
            "https://bad host.example",
            "file://",
            "file:///",
            "https://example.com/\r\nfoo",
            "",
            "   ",
            "example.com",
            r"C:\definitely-missing-inertial-launch-test-file.html",
        ];
        for input in rejected {
            assert_eq!(normalize_arg(OsStr::new(input)), None, "{input}");
        }
    }

    #[test]
    fn converts_existing_local_files_to_file_urls_and_ignores_directories() {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let dir = std::env::temp_dir().join(format!(
            "inertial-launch-args-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir_all(&dir).unwrap();
        let simple = dir.join("index.html");
        let special = dir.join("my page #1 [draft] 100% caf\u{e9}.htm");
        fs::write(&simple, b"<!doctype html><p>hi</p>").unwrap();
        fs::write(&special, b"<!doctype html><p>special</p>").unwrap();

        assert_eq!(normalize_arg(dir.as_os_str()), None);

        let simple_url = normalize_arg(simple.as_os_str()).unwrap();
        assert!(simple_url.starts_with("file:///"), "{simple_url}");
        assert!(simple_url.ends_with("/index.html"), "{simple_url}");

        let special_url = normalize_arg(special.as_os_str()).unwrap();
        assert!(special_url.starts_with("file:///"), "{special_url}");
        assert!(
            special_url.ends_with("/my%20page%20%231%20%5Bdraft%5D%20100%25%20caf%C3%A9.htm"),
            "{special_url}"
        );

        let parsed = parse_args([
            OsStr::new("--type=browser"),
            OsStr::new("javascript:alert(1)"),
            OsStr::new("inertial://newtab"),
            OsStr::new("https://example.com"),
            dir.as_os_str(),
            simple.as_os_str(),
            OsStr::new("-x"),
            special.as_os_str(),
        ]);
        assert_eq!(
            parsed,
            vec!["https://example.com".to_owned(), simple_url, special_url]
        );

        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn path_to_file_url_handles_verbatim_and_unc_paths() {
        assert_eq!(
            path_to_file_url(Path::new(r"\\?\C:\Users\me\My File #1.html")).as_deref(),
            Some("file:///C:/Users/me/My%20File%20%231.html")
        );
        assert_eq!(
            path_to_file_url(Path::new(r"\\?\UNC\filesrv\share\my page.html")).as_deref(),
            Some("file://filesrv/share/my%20page.html")
        );
        assert_eq!(
            path_to_file_url(Path::new(r"\\filesrv\share\dir\a%b.html")).as_deref(),
            Some("file://filesrv/share/dir/a%25b.html")
        );
        assert_eq!(
            path_to_file_url(Path::new("c:/dir/page.html")).as_deref(),
            Some("file:///C:/dir/page.html")
        );
    }
}
