use crate::locale::tr;
use std::io::Read;
use std::net::{Ipv4Addr, SocketAddrV4, UdpSocket};
use std::path::PathBuf;
use std::sync::{
    atomic::{AtomicBool, Ordering},
    mpsc, Arc, Mutex,
};
use std::time::{Duration, Instant};

use anyhow::{bail, Context, Result};
use eframe::egui;
use ob_format::DeviceIdentity;
use qrcode::{Color, QrCode};
use serde_json::{json, Value};
use tiny_http::{Header, Request, Response, Server};

const LIFETIME: Duration = Duration::from_secs(300);
const MAX_QUEUE: usize = 4 * 1024 * 1024;

pub struct Pairing {
    address: SocketAddrV4,
    expires: Instant,
    code: QrCode,
    cancel: Arc<AtomicBool>,
    finished: mpsc::Receiver<Result<()>>,
    committing: Arc<Mutex<()>>,
    pub phone_ip: String,
    pub phone_passcode: String,
    pub input_error: Option<String>,
    manual_job: bool,
}

impl Pairing {
    pub fn start(package: PathBuf, device: DeviceIdentity) -> Result<Self> {
        let route = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0))?;
        route.connect((Ipv4Addr::new(192, 0, 2, 1), 9))?;
        let std::net::IpAddr::V4(ip) = route.local_addr()?.ip() else {
            bail!("Connect this computer to a local IPv4 network.");
        };
        if !ip.is_private() && !ip.is_link_local() {
            bail!("Connect this computer to a local IPv4 network.");
        }
        let server = Server::http(SocketAddrV4::new(ip, 0)).map_err(anyhow::Error::msg)?;
        let address = SocketAddrV4::new(
            ip,
            server
                .server_addr()
                .to_ip()
                .context("The Wi-Fi server has no address.")?
                .port(),
        );
        let password = uuid::Uuid::new_v4().simple().to_string();
        let code = QrCode::new(format!(
            "openbudget://wifi?ip={ip}&port={}&password={password}",
            address.port()
        ))?;
        let expires = Instant::now() + LIFETIME;
        let cancel = Arc::new(AtomicBool::new(false));
        let worker_cancel = Arc::clone(&cancel);
        let committing = Arc::new(Mutex::new(()));
        let worker_commit = Arc::clone(&committing);
        let (done, finished) = mpsc::channel();
        std::thread::spawn(move || {
            let result = serve(
                server,
                package,
                device,
                &password,
                expires,
                &worker_cancel,
                &worker_commit,
                &done,
            );
            let _ = done.send(result);
        });
        Ok(Self {
            address,
            expires,
            code,
            cancel,
            finished,
            committing,
            phone_ip: String::new(),
            phone_passcode: String::new(),
            input_error: None,
            manual_job: false,
        })
    }

    pub fn result(&self) -> Option<Result<()>> {
        match self.finished.try_recv() {
            Ok(result) => Some(result),
            Err(mpsc::TryRecvError::Empty) => {
                if !self.manual_job && (self.stopped() || Instant::now() >= self.expires) {
                    self.stop();
                    if let Ok(_guard) = self.committing.try_lock() {
                        return Some(
                            self.finished
                                .try_recv()
                                .unwrap_or_else(|_| Err(anyhow::anyhow!("Wi-Fi pairing ended."))),
                        );
                    }
                }
                None
            }
            Err(mpsc::TryRecvError::Disconnected) => {
                Some(Err(anyhow::anyhow!("Wi-Fi pairing stopped.")))
            }
        }
    }

    pub fn syncing(&self) -> bool {
        self.manual_job
    }

    pub fn connect_phone(&mut self, package: PathBuf, device: DeviceIdentity) -> Result<()> {
        let ip: Ipv4Addr = self
            .phone_ip
            .trim()
            .parse()
            .context(tr("Enter the phone’s local IPv4 address."))?;
        if !ip.is_private() && !ip.is_link_local() {
            bail!("{}", tr("Enter the phone’s local IPv4 address."));
        }
        let passcode = self.phone_passcode.trim().to_owned();
        if passcode.len() != 8 || !passcode.bytes().all(|ch| ch.is_ascii_alphanumeric()) {
            bail!("{}", tr("Enter the eight-character passcode shown on the phone."));
        }
        let _guard = self
            .committing
            .try_lock()
            .map_err(|_| anyhow::anyhow!("A QR sync is already in progress."))?;
        if let Ok(result) = self.finished.try_recv() {
            let (send, receive) = mpsc::channel();
            let _ = send.send(result);
            self.finished = receive;
            return Ok(());
        }
        self.stop();
        let (done, finished) = mpsc::channel();
        self.finished = finished;
        self.manual_job = true;
        std::thread::spawn(move || {
            let _ = done.send(ob_mobile::send_to_phone(
                SocketAddrV4::new(ip, 5250),
                &passcode,
                package,
                device,
            ));
        });
        Ok(())
    }

    pub fn draw(&self, ui: &mut egui::Ui) {
        let side = self.code.width();
        let pixels_per_point = ui.ctx().pixels_per_point();
        let available = ui.available_width().min(184.0);
        let scale = ((available * pixels_per_point / (side + 8) as f32)
            .floor()
            .max(1.0))
            / pixels_per_point;
        let (rect, _) = ui.allocate_exact_size(
            egui::Vec2::splat((side + 8) as f32 * scale),
            egui::Sense::hover(),
        );
        let snapped = egui::pos2(
            (rect.min.x * pixels_per_point).round() / pixels_per_point,
            (rect.min.y * pixels_per_point).round() / pixels_per_point,
        );
        let rect = egui::Rect::from_min_size(snapped, rect.size());
        ui.painter().rect_filled(rect, 3.0, egui::Color32::WHITE);
        let origin = rect.min + egui::Vec2::splat(4.0 * scale);
        for y in 0..side {
            for x in 0..side {
                if self.code[(x, y)] == Color::Dark {
                    let pos = origin + egui::vec2(x as f32 * scale, y as f32 * scale);
                    ui.painter().rect_filled(
                        egui::Rect::from_min_size(pos, egui::Vec2::splat(scale)),
                        0.0,
                        egui::Color32::BLACK,
                    );
                }
            }
        }
        ui.add_space(3.0);
        let remaining = self
            .expires
            .saturating_duration_since(Instant::now())
            .as_secs();
        ui.label(
            egui::RichText::new(format!(
                "{}  ·  {:02}:{:02}",
                self.address,
                remaining / 60,
                remaining % 60
            ))
            .monospace()
            .small(),
        );
    }

    pub fn stop(&self) {
        self.cancel.store(true, Ordering::Release);
    }

    pub fn stopped(&self) -> bool {
        self.cancel.load(Ordering::Acquire)
    }
}

impl Drop for Pairing {
    fn drop(&mut self) {
        self.stop();
    }
}

fn serve(
    server: Server,
    package: PathBuf,
    device: DeviceIdentity,
    password: &str,
    expires: Instant,
    cancel: &AtomicBool,
    committing: &Mutex<()>,
    done: &mpsc::Sender<Result<()>>,
) -> Result<()> {
    let auth = format!("Bearer {password}");
    while !cancel.load(Ordering::Acquire) && Instant::now() < expires {
        let Some(mut request) = server.recv_timeout(Duration::from_millis(200))? else {
            continue;
        };
        if request.method() != &tiny_http::Method::Post || request.url() != "/pair" {
            let _ = request.respond(Response::empty(404));
            continue;
        }
        if !request
            .headers()
            .iter()
            .any(|h| h.field.equiv("Authorization") && h.value.as_str() == auth)
        {
            let _ = request.respond(Response::empty(401));
            continue;
        }
        let data = read_queue(&mut request);
        let commit = committing
            .lock()
            .map_err(|_| anyhow::anyhow!("Wi-Fi sync is unavailable."))?;
        let result = data.and_then(|data| {
            if cancel.load(Ordering::Acquire) || Instant::now() >= expires {
                bail!("Wi-Fi pairing expired.");
            }
            ob_mobile::install_wifi_entries(&package, device.clone(), &data)
        });
        match result {
            Ok(snapshot) => {
                let _ = done.send(Ok(()));
                drop(commit);
                let payload = serde_json::to_vec(&snapshot)?;
                let _ =
                    request.respond(Response::from_data(payload).with_header(
                        Header::from_bytes("Content-Type", "application/json").unwrap(),
                    ));
                return Ok(());
            }
            Err(error) => {
                drop(commit);
                let _ = request.respond(
                    Response::from_string(json!({"error": error.to_string()}).to_string())
                        .with_status_code(409),
                );
                return Err(error);
            }
        }
    }
    bail!("Wi-Fi pairing ended.");
}

fn read_queue(request: &mut Request) -> Result<Value> {
    let length = request
        .body_length()
        .context("Expected a bounded Wi-Fi request.")?;
    if length == 0 || length > MAX_QUEUE {
        bail!("The Wi-Fi request is too large or empty.");
    }
    let mut body = Vec::with_capacity(length);
    request
        .as_reader()
        .take(length as u64)
        .read_to_end(&mut body)?;
    if body.len() != length {
        bail!("The Wi-Fi request was incomplete.");
    }
    let data: Value = serde_json::from_slice(&body)?;
    if data["version"] != 1 {
        bail!("Unsupported Wi-Fi pairing version.");
    }
    Ok(data)
}

#[cfg(test)]
mod tests {
    use super::*;
    use ob_format::{Editor, NewAccount};
    use ob_model::{AccountType, Money};
    use std::io::Write;
    use std::net::{Shutdown, TcpStream};

    #[test]
    fn manual_pairing_exchanges_queue_and_snapshot() -> Result<()> {
        let root =
            std::env::temp_dir().join(format!("jolly-budget-manual-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir(&root)?;
        let result = (|| {
            let package = root.join("Manual.ynab4");
            let device = DeviceIdentity::generate("Desktop");
            crate::export::create_budget(&package, &device)?;
            let server = Server::http(("127.0.0.1", 0)).map_err(anyhow::Error::msg)?;
            let std::net::SocketAddr::V4(address) = server.server_addr().to_ip().unwrap() else {
                unreachable!();
            };
            let worker = std::thread::spawn(move || -> Result<()> {
                let next = || {
                    server
                        .recv_timeout(Duration::from_secs(5))?
                        .context("Timed out waiting for desktop")
                };
                let queue = next()?;
                assert_eq!(queue.url(), "/open-budget/queue");
                assert!(queue
                    .headers()
                    .iter()
                    .any(|header| header.field.equiv("Authorization")
                        && header.value.as_str() == "Bearer Phone123"));
                queue.respond(Response::from_string(
                    r#"{"version":1,"accounts":[],"entries":[]}"#,
                ))?;
                let mut snapshot = next()?;
                assert_eq!(snapshot.url(), "/open-budget/snapshot");
                let mut body = String::new();
                snapshot.as_reader().read_to_string(&mut body)?;
                let data: Value = serde_json::from_str(&body)?;
                assert!(data["budget"]["accounts"].is_array());
                assert_eq!(data["accepted"], json!([]));
                snapshot.respond(Response::empty(200))?;
                Ok(())
            });
            let exchange = ob_mobile::send_to_phone(address, "Phone123", package, device);
            worker.join().unwrap()?;
            exchange
        })();
        std::fs::remove_dir_all(&root)?;
        result
    }

    #[test]
    fn desktop_accepts_the_pairing_passcode_and_retries_have_one_transaction() -> Result<()> {
        let root = std::env::temp_dir().join(format!("jolly-budget-wifi-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir(&root)?;
        let result = (|| {
            let package = root.join("Pairing.ynab4");
            let device = DeviceIdentity::generate("Desktop");
            crate::export::create_budget(&package, &device)?;
            let mut editor = Editor::open(&package, device.clone())?;
            let account = editor.add_account(NewAccount {
                name: "Checking".into(),
                account_type: AccountType::Checking,
                on_budget: true,
                balance: Money::from_milli(0),
                date: "2026-11-30".parse()?,
            })?;
            editor.save()?;
            let entry_id = "aaaaaaaaaaaaaaaaaaaaaaaa";
            let payload = json!({
                "version": 1,
                "accounts": [account],
                "entries": [{
                    "id": entry_id, "account": account,
                    "date": "2026-11-30", "amount": -4000, "memo": "QR test",
                }],
            })
            .to_string();

            for _ in 0..2 {
                let server = Server::http(("127.0.0.1", 0)).map_err(anyhow::Error::msg)?;
                let addr = server.server_addr().to_ip().unwrap();
                let worker_path = package.clone();
                let worker_device = device.clone();
                let (done, _result) = mpsc::channel();
                let worker = std::thread::spawn(move || {
                    serve(
                        server,
                        worker_path,
                        worker_device,
                        "secret",
                        Instant::now() + Duration::from_secs(5),
                        &AtomicBool::new(false),
                        &Mutex::new(()),
                        &done,
                    )
                });
                let post = |token: &str| -> Result<String> {
                    let mut stream = TcpStream::connect(addr)?;
                    stream.set_read_timeout(Some(Duration::from_secs(5)))?;
                    write!(stream, "POST /pair HTTP/1.0\r\nAuthorization: Bearer {token}\r\nContent-Length: {}\r\n\r\n{payload}", payload.len())?;
                    stream.shutdown(Shutdown::Write)?;
                    let mut response = String::new();
                    stream.read_to_string(&mut response)?;
                    Ok(response)
                };
                assert!(post("invalid")?.starts_with("HTTP/1.0 401"));
                let response = post("secret")?;
                assert!(response.starts_with("HTTP/1.0 200"), "{response}");
                assert!(response.contains(entry_id));
                worker.join().unwrap()?;
            }
            let budget = ob_format::open(&package)?;
            assert_eq!(
                budget.raw["transactions"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .filter(|row| row["memo"] == "QR test")
                    .count(),
                1,
            );
            Ok(())
        })();
        std::fs::remove_dir_all(&root)?;
        result
    }
}
