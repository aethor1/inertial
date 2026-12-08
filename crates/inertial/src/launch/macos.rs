use super::{
    normalize_url, CONNECT_TIMEOUT, DISPATCH_TIMEOUT, MAX_PAYLOAD_BYTES, MAX_URLS_PER_MESSAGE,
};
use crate::platform::{bind_socket, data_dir, peer_is_current_user};
use std::{
    fs,
    io::{self, BufRead, BufReader, Read, Write},
    net::Shutdown,
    os::unix::net::UnixStream,
    path::PathBuf,
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Sender},
        Arc, Mutex,
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

pub fn command_line() -> String {
    std::env::args().collect::<Vec<_>>().join(" ")
}

pub fn default_pipe_path() -> Result<String, String> {
    let data = data_dir();
    let path = data.join("open.sock");
    let path = if path.as_os_str().len() < 100 {
        path
    } else {
        let key = inertial_cli::profile_key(&data).map_err(|e| e.to_string())?;
        std::env::temp_dir().join(format!("inertial-open-{key}.sock"))
    };
    Ok(path.to_string_lossy().into_owned())
}

pub fn forward(urls: &[String]) -> Result<(), String> {
    forward_to(&default_pipe_path()?, urls)
}

pub fn forward_to(pipe: &str, urls: &[String]) -> Result<(), String> {
    let mut stream = connect(pipe).map_err(|e| e.to_string())?;
    if !peer_is_current_user(&stream) {
        return Err("launch socket is not owned by the current user".into());
    }
    let mut payload = serde_json::to_vec(urls).map_err(|e| e.to_string())?;
    payload.push(b'\n');
    stream.write_all(&payload).map_err(|e| e.to_string())?;
    let _ = stream.set_read_timeout(Some(DISPATCH_TIMEOUT + Duration::from_secs(1)));
    let mut reply = String::new();
    let _ = BufReader::new(stream).read_line(&mut reply);
    Ok(())
}

fn connect(pipe: &str) -> io::Result<UnixStream> {
    let deadline = Instant::now() + CONNECT_TIMEOUT;
    loop {
        match UnixStream::connect(pipe) {
            Ok(stream) => return Ok(stream),
            Err(_) if Instant::now() < deadline => thread::sleep(Duration::from_millis(20)),
            Err(error) => return Err(error),
        }
    }
}

pub struct LaunchServer {
    stop: Arc<AtomicBool>,
    active: Arc<Mutex<Option<Sender<()>>>>,
    current: Arc<Mutex<Option<UnixStream>>>,
    thread: Option<JoinHandle<()>>,
    path: PathBuf,
}

pub fn start(
    dispatch: impl Fn(Vec<String>, Sender<()>) + Send + Sync + 'static,
) -> Result<LaunchServer, String> {
    start_at(&default_pipe_path()?, dispatch)
}

pub fn start_at(
    pipe: &str,
    dispatch: impl Fn(Vec<String>, Sender<()>) + Send + Sync + 'static,
) -> Result<LaunchServer, String> {
    let path = PathBuf::from(pipe);
    let listener = bind_socket(&path).map_err(|e| e.to_string())?;
    let stop = Arc::new(AtomicBool::new(false));
    let active = Arc::new(Mutex::new(None));
    let current = Arc::new(Mutex::new(None::<UnixStream>));
    let (stopping, waiting, serving) = (stop.clone(), active.clone(), current.clone());
    let thread = thread::Builder::new()
        .name("inertial-launch".into())
        .spawn(move || {
            for stream in listener.incoming() {
                if stopping.load(Ordering::Acquire) {
                    break;
                }
                let Ok(stream) = stream else { continue };
                if !peer_is_current_user(&stream) {
                    continue;
                }
                *serving.lock().unwrap_or_else(|e| e.into_inner()) = stream.try_clone().ok();
                if !stopping.load(Ordering::Acquire) {
                    serve(stream, &stopping, &waiting, &dispatch);
                }
                serving.lock().unwrap_or_else(|e| e.into_inner()).take();
            }
        })
        .map_err(|e| e.to_string())?;
    Ok(LaunchServer {
        stop,
        active,
        current,
        thread: Some(thread),
        path,
    })
}

fn serve(
    mut stream: UnixStream,
    stop: &AtomicBool,
    active: &Mutex<Option<Sender<()>>>,
    dispatch: &impl Fn(Vec<String>, Sender<()>),
) {
    let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
    let Ok(reader) = stream.try_clone() else {
        return;
    };
    let mut line = Vec::new();
    let read = BufReader::new(reader)
        .take(MAX_PAYLOAD_BYTES as u64 + 1)
        .read_until(b'\n', &mut line);
    if read.is_err() || line.last() != Some(&b'\n') || stop.load(Ordering::Acquire) {
        return;
    }
    let Ok(raw) = serde_json::from_slice::<Vec<String>>(&line) else {
        return;
    };
    let urls: Vec<String> = raw
        .into_iter()
        .filter_map(|url| normalize_url(&url))
        .take(MAX_URLS_PER_MESSAGE)
        .collect();
    let (tx, rx) = mpsc::channel();
    {
        let mut slot = active.lock().unwrap_or_else(|e| e.into_inner());
        if stop.load(Ordering::Acquire) {
            return;
        }
        *slot = Some(tx.clone());
    }
    dispatch(urls, tx);
    let _ = rx.recv_timeout(DISPATCH_TIMEOUT);
    active.lock().unwrap_or_else(|e| e.into_inner()).take();
    if !stop.load(Ordering::Acquire) {
        let _ = stream.write_all(b"ok\n");
    }
}

impl Drop for LaunchServer {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        if let Some(done) = self.active.lock().unwrap_or_else(|e| e.into_inner()).take() {
            let _ = done.send(());
        }
        if let Some(stream) = self
            .current
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .as_ref()
        {
            let _ = stream.shutdown(Shutdown::Both);
        }
        let _ = UnixStream::connect(&self.path);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
        let _ = fs::remove_file(&self.path);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicU64;

    fn test_pipe() -> String {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        std::env::temp_dir()
            .join(format!(
                "il-{}-{}.sock",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ))
            .to_string_lossy()
            .into_owned()
    }

    fn stop_promptly(server: LaunchServer) {
        let (tx, rx) = mpsc::channel();
        thread::spawn(move || {
            drop(server);
            tx.send(()).unwrap();
        });
        rx.recv_timeout(Duration::from_secs(2))
            .expect("launch thread did not stop");
    }

    #[test]
    fn launch_socket_forwards_urls_filters_disallowed_and_stops_promptly() {
        let pipe = test_pipe();
        let (tx, rx) = mpsc::channel();
        let server = start_at(&pipe, move |urls, done| {
            tx.send(urls).unwrap();
            let _ = done.send(());
        })
        .unwrap();
        forward_to(
            &pipe,
            &[
                "https://one.example".to_owned(),
                "https://two.example".to_owned(),
            ],
        )
        .unwrap();
        assert_eq!(
            rx.recv_timeout(Duration::from_secs(2)).unwrap(),
            vec![
                "https://one.example".to_owned(),
                "https://two.example".to_owned()
            ]
        );
        forward_to(&pipe, &[]).unwrap();
        assert_eq!(
            rx.recv_timeout(Duration::from_secs(2)).unwrap(),
            Vec::<String>::new()
        );
        forward_to(
            &pipe,
            &[
                "https://good.example".to_owned(),
                "javascript:alert(1)".to_owned(),
                "inertial://ui/index.html".to_owned(),
                "file:///tmp/ok.html".to_owned(),
            ],
        )
        .unwrap();
        assert_eq!(
            rx.recv_timeout(Duration::from_secs(2)).unwrap(),
            vec![
                "https://good.example".to_owned(),
                "file:///tmp/ok.html".to_owned()
            ]
        );
        let idle_client = UnixStream::connect(&pipe).unwrap();
        stop_promptly(server);
        drop(idle_client);
        assert!(UnixStream::connect(&pipe).is_err());
    }
}
