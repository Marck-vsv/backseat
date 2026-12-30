//! Página local que assiste à transmissão e devolve as medidas.

use std::path::Path;
use std::sync::mpsc::Sender;

use serde::{Deserialize, Serialize};
use tiny_http::{Header, Method, Request, Response, Server};

use crate::publish::{IDENTITY, MediaKey};
use crate::server;

pub const ADDRESS: &str = "127.0.0.1:7899";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Role {
    Viewer,
    /// Entra na sala com a chave errada. Não pode ver nada.
    Intruder,
}

impl Role {
    pub fn url(self) -> String {
        format!("http://{ADDRESS}/{}", self.path())
    }

    fn path(self) -> &'static str {
        match self {
            Self::Viewer => "",
            Self::Intruder => "?papel=intruso",
        }
    }

    fn of(url: &str) -> Self {
        if url.ends_with("papel=intruso") {
            Self::Intruder
        } else {
            Self::Viewer
        }
    }
}

/// Contadores desde o início, medidos no navegador.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Stats {
    /// Relógio do navegador, em ms.
    pub time: f64,
    pub decoded: u64,
    pub dropped: u64,
    pub freezes: u64,
    pub freeze_seconds: f64,
    pub bytes: u64,
    pub key_frames: u64,
    /// Quadros que chegaram inteiros, mesmo os que não foram decodificados.
    pub received: u64,
    /// Pode diminuir, quando um pacote dado como perdido chega atrasado.
    pub packets_lost: i64,
    pub retransmitted: u64,
    pub key_requests: u64,
    /// Soma dos intervalos entre quadros exibidos, em segundos, e dos seus quadrados.
    pub interval: f64,
    pub interval_squared: f64,
    pub decode_seconds: f64,
    pub width: u32,
    pub height: u32,
    pub decoder: String,
    /// Cor no centro de cada quadrante, em RGB.
    pub colors: Vec<[u8; 3]>,
    pub errors: Vec<String>,
}

#[derive(Serialize)]
struct Config<'a> {
    url: &'a str,
    token: String,
    publisher: &'a str,
    /// No app, a chave chega por um envelope cifrado. Aqui a página é local e de teste.
    key: Vec<u8>,
}

pub fn serve(key: MediaKey, stats: Sender<(Role, Stats)>) -> Result<(), String> {
    let server = Server::http(ADDRESS).map_err(|e| format!("ao abrir {ADDRESS}: {e}"))?;
    std::thread::spawn(move || {
        for request in server.incoming_requests() {
            // Um navegador que feche a conexão no meio não é problema nosso.
            let _ = answer(request, &key, &stats);
        }
    });
    Ok(())
}

fn answer(
    mut request: Request,
    key: &MediaKey,
    stats: &Sender<(Role, Stats)>,
) -> Result<(), String> {
    let failed = |e: std::io::Error| e.to_string();
    // Impede que um site aberto no navegador leia a chave fingindo ser esta página.
    let local = request
        .headers()
        .iter()
        .any(|h| h.field.equiv("Host") && h.value.as_str() == ADDRESS);
    if !local {
        return request.respond(Response::empty(403)).map_err(failed);
    }
    let url = request.url().to_owned();
    let role = Role::of(&url);
    let path = url.split('?').next().unwrap_or_default();
    if path == "/stats" && *request.method() == Method::Post {
        let mut body = String::new();
        request
            .as_reader()
            .read_to_string(&mut body)
            .map_err(failed)?;
        if let Ok(report) = serde_json::from_str(&body) {
            let _ = stats.send((role, report));
        }
        return request.respond(Response::empty(204)).map_err(failed);
    }
    let web = Path::new(env!("CARGO_MANIFEST_DIR")).join("web");
    let library = web.join("node_modules/livekit-client/dist");
    let (content, kind) = match path {
        "/" => (std::fs::read(web.join("index.html")), "text/html"),
        "/viewer.js" => (std::fs::read(web.join("viewer.js")), "text/javascript"),
        "/livekit-client.mjs" => (
            std::fs::read(library.join("livekit-client.esm.mjs")),
            "text/javascript",
        ),
        "/e2ee-worker.mjs" => (
            std::fs::read(library.join("livekit-client.e2ee.worker.mjs")),
            "text/javascript",
        ),
        "/config" => (Ok(config(role, key)?), "application/json"),
        _ => return request.respond(Response::empty(404)).map_err(failed),
    };
    let header = Header::from_bytes("Content-Type", format!("{kind}; charset=utf-8"))
        .expect("cabeçalho fixo e válido");
    match content {
        Ok(content) => request.respond(Response::from_data(content).with_header(header)),
        Err(_) => {
            request.respond(Response::from_string("rode npm ci em web/").with_status_code(500))
        }
    }
    .map_err(failed)
}

fn config(role: Role, key: &MediaKey) -> Result<Vec<u8>, String> {
    let (identity, key) = match role {
        Role::Viewer => ("espectador", *key),
        Role::Intruder => ("intruso", crate::publish::random_key()),
    };
    serde_json::to_vec(&Config {
        url: server::URL,
        token: server::token(identity, false)?,
        publisher: IDENTITY,
        key: key.to_vec(),
    })
    .map_err(|e| e.to_string())
}
