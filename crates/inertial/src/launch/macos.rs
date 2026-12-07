use std::sync::mpsc::Sender;

const UNAVAILABLE: &str = "launch forwarding is not available on macOS yet";

pub struct LaunchServer;

pub fn command_line() -> String {
    std::env::args().collect::<Vec<_>>().join(" ")
}

// shortcut: second launches and default-browser opens are not forwarded on macOS, add the launch socket and application:openURLs: in M4
pub fn forward(_urls: &[String]) -> Result<(), String> {
    Err(UNAVAILABLE.into())
}

pub fn start(
    _dispatch: impl Fn(Vec<String>, Sender<()>) + Send + Sync + 'static,
) -> Result<LaunchServer, String> {
    Err(UNAVAILABLE.into())
}
