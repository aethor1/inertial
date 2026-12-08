use super::{authorized, Credentials};
use crate::platform::{bind_socket, peer_is_current_user};
use inertial_cli::protocol::{Request, Response};
use std::{
    fs,
    io::{self, Read, Write},
    net::Shutdown,
    os::unix::net::UnixStream,
    path::PathBuf,
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Sender},
        Arc, Mutex,
    },
    thread::{self, JoinHandle},
    time::Duration,
};

const MAX_LINE: usize = 1_048_576;

pub(super) fn fill_random(bytes: &mut [u8]) -> bool {
    fs::File::open("/dev/urandom")
        .and_then(|mut file| file.read_exact(bytes))
        .is_ok()
}

pub struct AgentServer {
    stop: Arc<AtomicBool>,
    active: Arc<Mutex<Option<Sender<Response>>>>,
    current: Arc<Mutex<Option<UnixStream>>>,
    thread: Option<JoinHandle<()>>,
    path: PathBuf,
}

pub fn start(
    credentials: &Credentials,
    dispatch: impl Fn(Request, Sender<Response>) + Send + Sync + 'static,
) -> Result<AgentServer, String> {
    let path = PathBuf::from(&credentials.config.pipe);
    let listener = bind_socket(&path).map_err(|error| error.to_string())?;
    let stop = Arc::new(AtomicBool::new(false));
    let active = Arc::new(Mutex::new(None));
    let current = Arc::new(Mutex::new(None::<UnixStream>));
    let (stopping, replying, serving) = (stop.clone(), active.clone(), current.clone());
    let token = credentials.token.clone();
    let thread = thread::Builder::new()
        .name("inertial-agent".into())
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
                    serve(stream, &token, &stopping, &replying, &dispatch);
                }
                serving.lock().unwrap_or_else(|e| e.into_inner()).take();
            }
        })
        .map_err(|error| error.to_string())?;
    Ok(AgentServer {
        stop,
        active,
        current,
        thread: Some(thread),
        path,
    })
}

fn serve(
    mut stream: UnixStream,
    token: &str,
    stop: &AtomicBool,
    active: &Mutex<Option<Sender<Response>>>,
    dispatch: &impl Fn(Request, Sender<Response>),
) {
    let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
    let mut input = Vec::new();
    let mut buffer = [0u8; 8192];
    while !stop.load(Ordering::Acquire) {
        let read = match stream.read(&mut buffer) {
            Ok(0) | Err(_) => return,
            Ok(read) => read,
        };
        input.extend_from_slice(&buffer[..read]);
        while let Some(end) = input.iter().position(|byte| *byte == b'\n') {
            if end > MAX_LINE {
                let _ = write_response(&mut stream, Response::failure("request too large"));
                return;
            }
            let line = input.drain(..=end).collect::<Vec<_>>();
            let _ = stream.set_read_timeout(None);
            let response = match serde_json::from_slice::<serde_json::Value>(&line) {
                Ok(value) if !authorized(value["token"].as_str().unwrap_or(""), token) => return,
                Ok(value) => match serde_json::from_value::<Request>(value) {
                    Ok(request) => {
                        let timeout = if request.cmd == "waitFor" {
                            request.args["timeoutMs"]
                                .as_u64()
                                .unwrap_or(10000)
                                .saturating_add(5000)
                        } else {
                            15000
                        };
                        let (tx, rx) = mpsc::channel();
                        {
                            let mut current = active.lock().unwrap_or_else(|e| e.into_inner());
                            if stop.load(Ordering::Acquire) {
                                return;
                            }
                            *current = Some(tx.clone());
                        }
                        dispatch(request, tx);
                        let response = rx
                            .recv_timeout(Duration::from_millis(timeout))
                            .unwrap_or_else(|_| Response::failure("agent request timed out"));
                        active.lock().unwrap_or_else(|e| e.into_inner()).take();
                        response
                    }
                    Err(error) => Response::failure(format!("invalid request: {error}")),
                },
                Err(error) => {
                    let _ = write_response(
                        &mut stream,
                        Response::failure(format!("invalid JSON: {error}")),
                    );
                    return;
                }
            };
            if stop.load(Ordering::Acquire) || write_response(&mut stream, response).is_err() {
                return;
            }
        }
        if input.len() > MAX_LINE {
            let _ = write_response(&mut stream, Response::failure("request too large"));
            return;
        }
    }
}

fn write_response(stream: &mut UnixStream, response: Response) -> io::Result<()> {
    let mut bytes = serde_json::to_vec(&response)?;
    bytes.push(b'\n');
    stream.write_all(&bytes)
}

impl Drop for AgentServer {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        if let Some(reply) = self.active.lock().unwrap_or_else(|e| e.into_inner()).take() {
            let _ = reply.send(Response::failure("agent control is off"));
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
    use serde_json::{json, Value};
    use std::{
        io::{BufRead, BufReader},
        os::unix::fs::PermissionsExt,
        sync::atomic::{AtomicU64, AtomicUsize},
        time::Instant,
    };

    fn credentials() -> Credentials {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let dir = std::env::temp_dir().join(format!(
            "ia-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir_all(&dir).unwrap();
        Credentials::with_config(inertial_cli::Config {
            pipe: dir.join("a.sock").to_string_lossy().into_owned(),
            token_file: dir.join("agent.token"),
        })
        .unwrap()
    }

    fn cleanup(credentials: &Credentials) {
        let _ = fs::remove_dir_all(credentials.config.token_file.parent().unwrap());
    }

    fn connect(credentials: &Credentials) -> UnixStream {
        UnixStream::connect(&credentials.config.pipe).unwrap()
    }

    fn request(stream: &mut UnixStream, value: Value) -> Response {
        writeln!(stream, "{value}").unwrap();
        let mut line = String::new();
        BufReader::new(stream.try_clone().unwrap())
            .read_line(&mut line)
            .unwrap();
        serde_json::from_str(&line).unwrap()
    }

    fn stop_promptly(server: AgentServer) {
        let (tx, rx) = mpsc::channel();
        thread::spawn(move || {
            drop(server);
            tx.send(()).unwrap();
        });
        rx.recv_timeout(Duration::from_secs(2))
            .expect("agent thread did not stop");
    }

    fn mode(path: &str) -> u32 {
        fs::metadata(path).unwrap().permissions().mode() & 0o777
    }

    #[test]
    fn socket_and_token_are_private_and_every_line_is_authenticated() {
        let credentials = credentials();
        let token = credentials.token.clone();
        let dispatched = Arc::new(AtomicUsize::new(0));
        let count = dispatched.clone();
        let server = start(&credentials, move |request, reply| {
            count.fetch_add(1, Ordering::SeqCst);
            reply
                .send(Response::success(json!({"cmd": request.cmd})))
                .unwrap();
        })
        .unwrap();
        assert_eq!(mode(&credentials.config.pipe), 0o600);
        assert_eq!(mode(credentials.config.token_file.to_str().unwrap()), 0o600);
        assert!(start(&credentials, |_, _| {}).is_err());
        for bad in [json!({"cmd":"tabs"}), json!({"token":"wrong","cmd":"tabs"})] {
            let mut stream = connect(&credentials);
            assert!(request(&mut stream, json!({"token":token,"cmd":"tabs"})).ok);
            writeln!(stream, "{bad}").unwrap();
            let mut rest = Vec::new();
            let _ = stream.read_to_end(&mut rest);
            assert!(rest.is_empty());
        }
        assert_eq!(dispatched.load(Ordering::SeqCst), 2);
        let mut stream = connect(&credentials);
        let response = request(&mut stream, json!({"token":token,"cmd":"see"}));
        assert_eq!(response.result.unwrap()["cmd"], "see");
        stop_promptly(server);
        drop(stream);
        assert!(UnixStream::connect(&credentials.config.pipe).is_err());
        cleanup(&credentials);
    }

    #[test]
    fn silent_clients_are_dropped_so_others_can_connect() {
        let credentials = credentials();
        let server = start(&credentials, |_, reply| {
            let _ = reply.send(Response::success(json!("ok")));
        })
        .unwrap();
        let _silent = connect(&credentials);
        let started = Instant::now();
        let mut stream = connect(&credentials);
        let response = request(&mut stream, json!({"token":credentials.token,"cmd":"tabs"}));
        assert!(response.ok);
        assert!(started.elapsed() < Duration::from_secs(9));
        stop_promptly(server);
        cleanup(&credentials);
    }

    #[test]
    fn tokens_rotate_and_are_removed() {
        let first = credentials();
        let second = Credentials::with_config(first.config.clone()).unwrap();
        assert_ne!(first.token, second.token);
        assert_eq!(second.token.len(), 64);
        let path = first.config.token_file.clone();
        first.remove();
        assert!(path.exists());
        let dir = path.parent().unwrap().to_owned();
        second.remove();
        assert!(!path.exists());
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn stops_promptly_while_idle_waiting_or_writing() {
        let credentials = credentials();
        stop_promptly(start(&credentials, |_, _| {}).unwrap());
        let server = start(&credentials, |_, _| {}).unwrap();
        let silent = connect(&credentials);
        stop_promptly(server);
        drop(silent);
        let (entered_tx, entered_rx) = mpsc::channel();
        let server = start(&credentials, move |_, _| entered_tx.send(()).unwrap()).unwrap();
        let mut waiting = connect(&credentials);
        writeln!(
            waiting,
            "{}",
            json!({"token":credentials.token,"cmd":"waitFor","timeoutMs":60000})
        )
        .unwrap();
        entered_rx.recv_timeout(Duration::from_secs(2)).unwrap();
        stop_promptly(server);
        let server = start(&credentials, |_, reply| {
            reply
                .send(Response::success(
                    json!({"data": "x".repeat(4 * 1024 * 1024)}),
                ))
                .unwrap();
        })
        .unwrap();
        let mut reader = connect(&credentials);
        writeln!(
            reader,
            "{}",
            json!({"token":credentials.token,"cmd":"shot"})
        )
        .unwrap();
        let mut byte = [0];
        reader.read_exact(&mut byte).unwrap();
        stop_promptly(server);
        cleanup(&credentials);
    }

    #[test]
    fn rejects_oversized_line_without_dispatch() {
        let credentials = credentials();
        let server = start(&credentials, |_, _| {
            panic!("oversized request was dispatched")
        })
        .unwrap();
        let mut stream = connect(&credentials);
        let _ = stream.write_all(&vec![b'x'; MAX_LINE + 1]);
        let mut line = String::new();
        BufReader::new(stream.try_clone().unwrap())
            .read_line(&mut line)
            .unwrap();
        let response: Response = serde_json::from_str(&line).unwrap();
        assert_eq!(response.error.as_deref(), Some("request too large"));
        stop_promptly(server);
        cleanup(&credentials);
    }
}
