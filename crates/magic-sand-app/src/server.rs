//! Serveur HTTP statique (fichiers web embarqués ou disque en mode dev) et passerelle WebSocket.

use std::fs;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

use crate::app::{ClientSlot, SharedApp};
use crate::commands::handle_client_command;
use crate::paths::embedded_web_file;
use crate::state::build_state_message;
use crate::ws::{
    compute_accept_key, read_ws_frame, write_ws_binary, write_ws_pong, write_ws_text, WsMessage,
};

pub fn bind_with_fallback(preferred_port: u16) -> Result<(TcpListener, u16), std::io::Error> {
    for port in preferred_port..=preferred_port.saturating_add(15) {
        if let Ok(listener) = TcpListener::bind(("127.0.0.1", port)) {
            return Ok((listener, port));
        }
    }
    TcpListener::bind(("127.0.0.1", 0)).map(|l| {
        let p = l.local_addr().map(|a| a.port()).unwrap_or(preferred_port);
        (l, p)
    })
}

pub fn run_http_server(
    listener: TcpListener,
    dev_web_dir: Option<PathBuf>,
    shared: Arc<Mutex<SharedApp>>,
    clients: Arc<Mutex<Vec<ClientSlot>>>,
    shutdown: Arc<AtomicBool>,
) {
    while !shutdown.load(Ordering::Relaxed) {
        match listener.accept() {
            Ok((stream, _)) => {
                let dir_c = dev_web_dir.clone();
                let shared_c = Arc::clone(&shared);
                let clients_c = Arc::clone(&clients);
                thread::spawn(move || {
                    handle_connection(stream, dir_c.as_deref(), shared_c, clients_c);
                });
            }
            Err(ref e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                thread::sleep(Duration::from_millis(20));
            }
            Err(_) => {
                thread::sleep(Duration::from_millis(50));
            }
        }
    }
}

fn handle_connection(
    mut stream: TcpStream,
    dev_web_dir: Option<&Path>,
    shared: Arc<Mutex<SharedApp>>,
    clients: Arc<Mutex<Vec<ClientSlot>>>,
) {
    let _ = stream.set_read_timeout(Some(Duration::from_secs(3)));
    let _ = stream.set_nodelay(true);

    let mut req_buf = [0u8; 8192];
    let n = match stream.read(&mut req_buf) {
        Ok(0) | Err(_) => return,
        Ok(n) => n,
    };

    let req_str = String::from_utf8_lossy(&req_buf[..n]);
    let mut lines = req_str.lines();
    let request_line = match lines.next() {
        Some(l) => l,
        None => return,
    };
    let mut parts = request_line.split_whitespace();
    let method = parts.next().unwrap_or("");
    let raw_path = parts.next().unwrap_or("/");
    let (path_only, query) = raw_path.split_once('?').unwrap_or((raw_path, ""));

    if method != "GET" {
        let _ = write_http_response(
            &mut stream,
            "405 Method Not Allowed",
            "text/plain",
            b"Method Not Allowed",
        );
        return;
    }

    let mut ws_key: Option<String> = None;
    for line in lines {
        if let Some((k, v)) = line.split_once(':') {
            if k.eq_ignore_ascii_case("Sec-WebSocket-Key") {
                ws_key = Some(v.trim().to_string());
            }
        }
    }

    if path_only == "/ws" {
        if let Some(key) = ws_key {
            let is_projector = query.split('&').any(|kv| kv == "role=projector");
            handle_websocket(stream, &key, is_projector, shared, clients);
            return;
        }
    }

    let file_rel = match path_only {
        "/" | "/index.html" => "index.html",
        "/projector" | "/projector.html" => "projector.html",
        other => other.trim_start_matches('/'),
    };

    if file_rel.contains("..") {
        let _ = write_http_response(&mut stream, "403 Forbidden", "text/plain", b"Forbidden");
        return;
    }

    if let Some(dir) = dev_web_dir {
        let file_path = dir.join(file_rel);
        if let Ok(bytes) = fs::read(&file_path) {
            let ct = mime_for_path(file_rel);
            let _ = write_http_response(&mut stream, "200 OK", ct, &bytes);
            return;
        }
    }

    if let Some((ct, bytes)) = embedded_web_file(file_rel) {
        let _ = write_http_response(&mut stream, "200 OK", ct, bytes);
    } else {
        let _ = write_http_response(
            &mut stream,
            "404 Not Found",
            "text/plain; charset=utf-8",
            b"Not Found",
        );
    }
}

fn mime_for_path(rel: &str) -> &'static str {
    if rel.ends_with(".html") {
        "text/html; charset=utf-8"
    } else if rel.ends_with(".css") {
        "text/css; charset=utf-8"
    } else if rel.ends_with(".js") {
        "application/javascript; charset=utf-8"
    } else if rel.ends_with(".json") {
        "application/json; charset=utf-8"
    } else if rel.ends_with(".svg") {
        "image/svg+xml"
    } else if rel.ends_with(".png") {
        "image/png"
    } else {
        "application/octet-stream"
    }
}

fn write_http_response(
    stream: &mut TcpStream,
    status: &str,
    content_type: &str,
    body: &[u8],
) -> std::io::Result<()> {
    let header = format!(
        "HTTP/1.1 {status}\r\n\
         Content-Type: {content_type}\r\n\
         Content-Length: {}\r\n\
         Cache-Control: no-cache\r\n\
         Connection: close\r\n\r\n",
        body.len()
    );
    stream.write_all(header.as_bytes())?;
    stream.write_all(body)?;
    stream.flush()
}

fn handle_websocket(
    mut stream: TcpStream,
    client_key: &str,
    is_projector: bool,
    shared: Arc<Mutex<SharedApp>>,
    clients: Arc<Mutex<Vec<ClientSlot>>>,
) {
    let accept = compute_accept_key(client_key);
    let handshake = format!(
        "HTTP/1.1 101 Switching Protocols\r\n\
         Upgrade: websocket\r\n\
         Connection: Upgrade\r\n\
         Sec-WebSocket-Accept: {accept}\r\n\r\n"
    );
    if stream.write_all(handshake.as_bytes()).is_err() || stream.flush().is_err() {
        return;
    }

    let _ = stream.set_read_timeout(Some(Duration::from_millis(12)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(2)));

    let want_rgb = Arc::new(AtomicBool::new(false));
    let pending_text = Arc::new(Mutex::new(Vec::new()));
    let pending_game = Arc::new(Mutex::new(None));
    let pending_elev = Arc::new(Mutex::new(None));
    let pending_water = Arc::new(Mutex::new(None));
    let pending_rgb = Arc::new(Mutex::new(None));
    let alive = Arc::new(AtomicBool::new(true));

    if let Ok(app) = shared.lock() {
        let initial = build_state_message(
            &app.settings,
            &app.colormaps,
            &app.kinect_status,
            app.kinect_connected,
            app.kinect_motor,
            app.kinect_fps,
            app.using_virtual,
            app.projector_clients + usize::from(is_projector),
            app.auto_calib.as_ref().map(|c| c.status_label()),
            None,
        );
        if write_ws_text(&mut stream, &initial).is_err() {
            return;
        }
        let active = app.aruco_tracker.active_markers();
        let g = app.game.frame_json(&active);
        if write_ws_text(&mut stream, &g).is_err() {
            return;
        }
    }

    if let Ok(mut list) = clients.lock() {
        list.push(ClientSlot {
            is_projector,
            want_rgb: Arc::clone(&want_rgb),
            pending_text: Arc::clone(&pending_text),
            pending_game: Arc::clone(&pending_game),
            pending_elev: Arc::clone(&pending_elev),
            pending_water: Arc::clone(&pending_water),
            pending_rgb: Arc::clone(&pending_rgb),
            alive: Arc::clone(&alive),
        });
    }

    loop {
        match read_ws_frame(&mut stream) {
            Ok(Some(WsMessage::Text(txt))) => {
                handle_client_command(&txt, &want_rgb, &shared);
            }
            Ok(Some(WsMessage::Ping(data))) => {
                if write_ws_pong(&mut stream, &data).is_err() {
                    break;
                }
            }
            Ok(Some(WsMessage::Close)) => break,
            Ok(None) => {}
            Err(_) => break,
        }

        let texts: Vec<String> = {
            let mut q = pending_text.lock().unwrap();
            std::mem::take(&mut *q)
        };
        for msg in texts {
            if write_ws_text(&mut stream, &msg).is_err() {
                alive.store(false, Ordering::Relaxed);
                return;
            }
        }

        if let Some(gmsg) = pending_game.lock().unwrap().take() {
            if write_ws_text(&mut stream, &gmsg).is_err() {
                break;
            }
        }

        if let Some(pkt) = pending_elev.lock().unwrap().take() {
            if write_ws_binary(&mut stream, &pkt).is_err() {
                break;
            }
        }

        if let Some(wpkt) = pending_water.lock().unwrap().take() {
            if write_ws_binary(&mut stream, &wpkt).is_err() {
                break;
            }
        }

        if want_rgb.load(Ordering::Relaxed) {
            if let Some(pkt) = pending_rgb.lock().unwrap().take() {
                if write_ws_binary(&mut stream, &pkt).is_err() {
                    break;
                }
            }
        }
    }

    alive.store(false, Ordering::Relaxed);
}
