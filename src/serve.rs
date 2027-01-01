//! Show the map from a small private server, so its buttons can change the
//! user's files. Only this computer can reach it, and only the browser that
//! was given the key can use it.

use crate::{detach, fix, map};
use serde_json::{Value, json};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{Ipv4Addr, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

/// An open map checks in every minute. Without one, stop after this long.
const IDLE: Duration = Duration::from_secs(2 * 60 * 60);
const LONGEST: u64 = 64 * 1024;

struct Server {
    folder: PathBuf,
    port: u16,
    key: String,
    /// The last time the map was used.
    used: Mutex<Instant>,
    /// Held during a change, so there's only ever one at a time.
    last: Mutex<Option<fix::Undo>>,
}

/// Start the server as its own process. Returns the address to open.
pub fn start(folder: &Path) -> Option<String> {
    let mut command = Command::new(std::env::current_exe().ok()?);
    command.arg("serve").arg(folder).stdin(Stdio::null()).stderr(Stdio::null());
    detach(&mut command);
    let mut child = command.stdout(Stdio::piped()).spawn().ok()?;
    let mut address = String::new();
    BufReader::new(child.stdout.take()?).read_line(&mut address).ok()?;
    let address = address.trim();
    address.starts_with("http://").then(|| address.to_string())
}

pub fn run(folder: &Path) -> Result<(), String> {
    let fail = |e: std::io::Error| format!("Can't start the map's server: {e}");
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).map_err(fail)?;
    let port = listener.local_addr().map_err(fail)?.port();
    let mut random = [0u8; 24];
    getrandom::fill(&mut random).map_err(|e| format!("Can't make a key: {e}"))?;
    let key: String = random.iter().map(|b| format!("{b:02x}")).collect();
    println!("http://127.0.0.1:{port}/?key={key}");
    let server = Arc::new(Server {
        folder: folder.to_path_buf(),
        port,
        key,
        used: Mutex::new(Instant::now()),
        last: Mutex::new(None),
    });
    let watch = Arc::clone(&server);
    // Tests can't wait for hours.
    let idle = std::env::var("INTERCHANGE_IDLE").ok().and_then(|s| s.parse().ok());
    let idle = idle.map_or(IDLE, Duration::from_secs);
    thread::spawn(move || {
        while watch.used.lock().is_ok_and(|t| t.elapsed() < idle) {
            thread::sleep(idle.min(Duration::from_secs(60)));
        }
        std::process::exit(0);
    });
    // Browsers hold spare connections open, so each one gets its own thread.
    for stream in listener.incoming().flatten() {
        let server = Arc::clone(&server);
        thread::spawn(move || server.answer(stream));
    }
    Ok(())
}

type Reply = (&'static str, String, &'static str, String);

fn said(status: &'static str, text: &str) -> Reply {
    (status, String::new(), "text/plain; charset=utf-8", text.to_string())
}

impl Server {
    fn answer(&self, mut stream: TcpStream) -> Option<()> {
        stream.set_read_timeout(Some(Duration::from_secs(10))).ok()?;
        stream.set_write_timeout(Some(Duration::from_secs(10))).ok()?;
        let mut reader = BufReader::new(stream.try_clone().ok()?.take(LONGEST));
        let mut first = String::new();
        reader.read_line(&mut first).ok()?;
        let (method, path) = first.split_once(' ')?;
        let path = path.split(' ').next()?;
        let mut headers = Vec::new();
        loop {
            let mut line = String::new();
            if reader.read_line(&mut line).ok()? == 0 {
                return None;
            }
            match line.trim_end().split_once(':') {
                Some((k, v)) => headers.push((k.to_ascii_lowercase(), v.trim().to_string())),
                None => break,
            }
        }
        let header =
            |name: &str| headers.iter().find(|(k, _)| k == name).map_or("", |(_, v)| v.as_str());
        let length: u64 = header("content-length").parse().unwrap_or(0);
        let mut body = Vec::new();
        reader.take(length.min(LONGEST)).read_to_end(&mut body).ok()?;

        let (status, more, kind, text) = self.reply(method, path, &header, &body);
        write!(
            stream,
            "HTTP/1.1 {status}\r\n{more}Content-Type: {kind}\r\nContent-Length: {}\r\n\
             Cache-Control: no-store\r\nReferrer-Policy: no-referrer\r\nX-Frame-Options: DENY\r\n\
             X-Content-Type-Options: nosniff\r\nConnection: close\r\n\r\n{text}",
            text.len()
        )
        .ok()
    }

    fn reply<'a>(
        &self,
        method: &str,
        path: &str,
        header: &dyn Fn(&str) -> &'a str,
        body: &[u8],
    ) -> Reply {
        let host = format!("127.0.0.1:{}", self.port);
        let refuse =
            || said("403 Forbidden", "This link has stopped working. Run interchange open again.");
        // Another website can't pretend to be this address.
        if header("host") != host {
            return refuse();
        }
        // The key is swapped for a cookie, so it doesn't stay in the address bar.
        let cookie = format!("interchange-{}={}", self.port, self.key);
        if method == "GET" && path == format!("/?key={}", self.key) {
            let more = format!(
                "Location: /\r\nSet-Cookie: {cookie}; HttpOnly; SameSite=Strict; Path=/\r\n"
            );
            return ("303 See Other", more, "text/plain", String::new());
        }
        if !header("cookie").split(';').any(|c| c.trim() == cookie) {
            return refuse();
        }
        if let Ok(mut used) = self.used.lock() {
            *used = Instant::now();
        }
        match (method, path) {
            ("GET", "/") => match map::page(&self.folder, true) {
                Ok(map) => ("200 OK", String::new(), "text/html; charset=utf-8", map.page),
                Err(e) => said("200 OK", &format!("Fix this, then reload the page:\n\n{e}")),
            },
            ("POST", "/ping" | "/edit")
                if header("origin") != format!("http://{host}")
                    || header("content-type") != "application/json" =>
            {
                refuse()
            }
            ("POST", "/ping") => said("200 OK", ""),
            ("POST", "/edit") => {
                let done = self.edit(&serde_json::from_slice(body).unwrap_or_default());
                let answer = match done {
                    Ok(()) => json!({"ok": true}),
                    Err(e) => json!({"error": e}),
                };
                ("200 OK", String::new(), "application/json", answer.to_string())
            }
            _ => said("404 Not Found", "There's nothing here."),
        }
    }

    fn edit(&self, ask: &Value) -> Result<(), String> {
        let mut last = self.last.lock().map_err(|_| "Reload the page and try again.")?;
        if ask["do"] == "undo" {
            fix::undo(last.as_ref().ok_or("There's nothing to undo.")?)?;
            *last = None;
        } else {
            *last = Some(fix::apply(&self.folder, ask)?);
        }
        // Keep the saved page the same as the one on screen.
        if let Ok(map) = map::build(&self.folder) {
            let _ = std::fs::write(self.folder.join("map.html"), map.page);
        }
        Ok(())
    }
}
