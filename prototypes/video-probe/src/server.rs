//! Servidor do LiveKit só para este PC, aberto e fechado junto com o probe.

use std::net::{IpAddr, TcpStream, UdpSocket};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use livekit_token::{AccessToken, VideoGrants};

use crate::job::Job;

pub const URL: &str = "ws://127.0.0.1:7880";
const ADDRESS: &str = "127.0.0.1:7880";
/// Credenciais fixas e públicas do modo `--dev`. Só servem para uso local.
const KEY: &str = "devkey";
const SECRET: &str = "secret";
const ROOM: &str = "video-probe";

/// Só a mídia usa o endereço do PC na rede local, porque o cliente nativo não conecta
/// por 127.0.0.1. Ela exige as credenciais trocadas na sinalização, que é só local.
/// A porta TCP fica desligada, porque abriria em todas as interfaces.
fn config(address: IpAddr) -> String {
    format!(
        "bind_addresses: [127.0.0.1]
rtc: {{ tcp_port: 0, ips: {{ includes: [{address}/32] }} }}"
    )
}

/// Endereço que o Windows usaria para sair do PC. Conectar um UDP não envia nada.
fn local_address() -> Result<IpAddr, String> {
    UdpSocket::bind("0.0.0.0:0")
        .and_then(|socket| {
            socket.connect("192.0.2.1:9")?;
            socket.local_addr()
        })
        .map(|address| address.ip())
        .map_err(|_| "o PC precisa estar em alguma rede, mesmo sem internet".into())
}

pub fn default_path() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join(".tools/livekit-server/livekit-server.exe")
}

pub fn start(program: &Path) -> Result<Job, String> {
    if TcpStream::connect(ADDRESS).is_ok() {
        return Err(format!("já existe um programa usando {ADDRESS}"));
    }
    let address = local_address()?;
    let child = Command::new(program)
        .args(["--dev", "--node-ip", &address.to_string()])
        .args(["--config-body", &config(address)])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| format!("ao abrir {}: {e}", program.display()))?;
    let mut job = Job::new(child).map_err(|e| e.to_string())?;
    let limit = Instant::now() + Duration::from_secs(10);
    while TcpStream::connect(ADDRESS).is_err() {
        if job.has_exited() || Instant::now() > limit {
            return Err("o livekit-server não abriu".into());
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    Ok(job)
}

pub fn token(identity: &str, can_publish: bool) -> Result<String, String> {
    AccessToken::with_api_key(KEY, SECRET)
        .with_identity(identity)
        .with_grants(VideoGrants {
            room_join: true,
            room: ROOM.into(),
            can_publish: Some(can_publish),
            can_subscribe: Some(!can_publish),
            ..Default::default()
        })
        .to_jwt()
        .map_err(|e| e.to_string())
}
