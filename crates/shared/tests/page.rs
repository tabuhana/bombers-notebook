//! `sound.js` in a real page, in a browser of its own that is hidden and muted.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::process::{Command, Stdio};
use std::sync::mpsc::channel;
use std::time::Duration;

const EDGE: &str = r"C:\Program Files (x86)\Microsoft\Edge\Application\msedge.exe";

/// Eight seconds of nothing.
fn long() -> Vec<u8> {
    let size: u32 = 8000 * 8;
    let mut file = Vec::new();
    file.extend(b"RIFF");
    file.extend((36 + size).to_le_bytes());
    file.extend(b"WAVEfmt \x10\0\0\0\x01\0\x01\0");
    file.extend(8000u32.to_le_bytes());
    file.extend(8000u32.to_le_bytes());
    file.extend(b"\x01\0\x08\0data");
    file.extend(size.to_le_bytes());
    file.resize(file.len() + size as usize, 128);
    file
}

/// What the page found, once it says so.
fn answer(mut line: TcpStream) -> Option<String> {
    let mut read = BufReader::new(line.try_clone().ok()?);
    let mut first = String::new();
    read.read_line(&mut first).ok()?;
    let mut size = 0;
    loop {
        let mut header = String::new();
        read.read_line(&mut header).ok()?;
        if header.trim().is_empty() {
            break;
        }
        if let Some(told) = header.to_lowercase().strip_prefix("content-length:") {
            size = told.trim().parse().ok()?;
        }
    }
    let mut told = vec![0; size];
    read.read_exact(&mut told).ok()?;
    let html = "text/html; charset=utf-8";
    let (kind, body) = match first.split(' ').nth(1)? {
        "/" => (html, include_bytes!("page.html").to_vec()),
        "/frame.html" => (html, include_bytes!("frame.html").to_vec()),
        "/sound.js" => ("text/javascript", bombers_shared::sound::IN_PAGE.into()),
        "/long.wav" => ("audio/wav", long()),
        _ => ("text/plain", Vec::new()),
    };
    let size = body.len();
    let head = format!(
        "HTTP/1.1 200 OK\r\ncontent-type: {kind}\r\ncontent-length: {size}\r\nconnection: close\r\n\r\n"
    );
    line.write_all(head.as_bytes()).ok()?;
    line.write_all(&body).ok()?;
    first
        .starts_with("POST /told")
        .then(|| String::from_utf8_lossy(&told).into())
}

#[test]
fn a_page_plays_as_loud_as_it_is_told() {
    let door = TcpListener::bind("127.0.0.1:0").unwrap();
    let page = format!("http://127.0.0.1:{}/", door.local_addr().unwrap().port());
    let (say, hear) = channel();
    std::thread::spawn(move || {
        for line in door.incoming().flatten() {
            let say = say.clone();
            std::thread::spawn(move || answer(line).map(|told| say.send(told)));
        }
    });
    let folder = tempfile::tempdir().unwrap().keep();
    let mut browser = Command::new(EDGE)
        .args(["--headless=new", "--mute-audio", "--no-first-run"])
        .arg("--autoplay-policy=no-user-gesture-required")
        .arg(format!("--user-data-dir={}", folder.display()))
        .arg(page)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let told = hear.recv_timeout(Duration::from_secs(40));
    browser.kill().unwrap();
    browser.wait().unwrap();
    // Its other processes let go of the folder a moment later.
    for _ in 0..100 {
        if std::fs::remove_dir_all(&folder).is_ok() {
            break;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    assert_eq!(told.expect("the page answers"), "all right");
}
