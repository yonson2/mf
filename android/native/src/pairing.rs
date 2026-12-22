//! Sign-in from a phone. A TV remote is a bad keyboard for an AniList token, so
//! the TV serves a page on the local network and shows its address as a QR code.

use std::net::{IpAddr, UdpSocket};
use std::sync::{Arc, Mutex};

use anilist_sdk::AniListClient;
use axum::{
    Form, Router,
    extract::State,
    http::StatusCode,
    response::{Html, IntoResponse, Response},
    routing::get,
};
use qrcode::{Color, QrCode};
use rand::Rng;
use serde::Deserialize;
use tokio::{net::TcpListener, sync::oneshot, task::JoinHandle};

use crate::{MfError, run};

const PAGE: &str = include_str!("pairing.html");
const DONE: &str = include_str!("pairing_done.html");
/// No characters that look alike, because the address can also be typed.
const PATH_CHARS: &[u8] = b"abcdefghjkmnpqrstuvwxyz23456789";

#[derive(uniffi::Record)]
pub struct Qr {
    pub width: u32,
    /// Row by row, `true` is a dark module.
    pub modules: Vec<bool>,
}

#[derive(uniffi::Object)]
pub struct Pairing {
    url: String,
    token: Mutex<Option<oneshot::Receiver<String>>>,
    server: JoinHandle<()>,
}

impl Drop for Pairing {
    fn drop(&mut self) {
        self.server.abort();
    }
}

type TokenSender = Arc<Mutex<Option<oneshot::Sender<String>>>>;

#[derive(Deserialize)]
struct TokenForm {
    token: String,
}

/// Starts the sign-in page.
#[uniffi::export]
pub async fn start_pairing() -> Result<Arc<Pairing>, MfError> {
    run(async {
        let failed = |e: std::io::Error| MfError::Failed(format!("No network connection: {e}"));
        let ip = lan_ip().map_err(failed)?;
        let listener = TcpListener::bind((ip, 0)).await.map_err(failed)?;
        let addr = listener.local_addr().map_err(failed)?;

        let (tx, rx) = oneshot::channel();
        let path = random_path();
        let app = router(&path, Arc::new(Mutex::new(Some(tx))));
        let server = tokio::spawn(async move {
            let _ = axum::serve(listener, app).await;
        });
        Ok(Arc::new(Pairing {
            url: format!("http://{addr}{path}"),
            token: Mutex::new(Some(rx)),
            server,
        }))
    })
    .await
}

#[uniffi::export]
impl Pairing {
    pub fn url(&self) -> String {
        self.url.clone()
    }

    pub fn qr(&self) -> Result<Qr, MfError> {
        let code = QrCode::new(&self.url).map_err(|e| MfError::Failed(e.to_string()))?;
        Ok(Qr {
            width: code.width() as u32,
            modules: code
                .to_colors()
                .into_iter()
                .map(|c| c == Color::Dark)
                .collect(),
        })
    }

    /// Returns the token once the user sends one that AniList accepts.
    pub async fn wait_for_token(&self) -> Result<String, MfError> {
        let rx = self.token.lock().unwrap().take();
        let rx = rx.ok_or_else(|| MfError::Failed("already waiting for a token".into()))?;
        rx.await
            .map_err(|_| MfError::Failed("the sign-in page closed".into()))
    }
}

fn router(path: &str, tx: TokenSender) -> Router {
    Router::new()
        .route(path, get(|| async { page("") }).post(receive_token))
        .with_state(tx)
}

async fn receive_token(State(tx): State<TokenSender>, Form(form): Form<TokenForm>) -> Response {
    let token = form.token.trim().to_string();
    // A header can't hold any other characters.
    if token.is_empty() || !token.chars().all(|c| c.is_ascii_graphic()) {
        let body = page("This is not an AniList token. Copy the full token and try again.");
        return (StatusCode::BAD_REQUEST, body).into_response();
    }
    let user = AniListClient::with_token(token.clone())
        .user()
        .get_current_user()
        .await;
    if let Err(error) = user {
        let (status, message) = match error.into() {
            MfError::Unauthorized => (
                StatusCode::BAD_REQUEST,
                "AniList did not accept this token. Copy the full token and try again.",
            ),
            MfError::Failed(_) => (
                StatusCode::BAD_GATEWAY,
                "Could not reach AniList. Try again in a moment.",
            ),
        };
        return (status, page(message)).into_response();
    }
    if let Some(tx) = tx.lock().unwrap().take() {
        let _ = tx.send(token);
    }
    Html(DONE).into_response()
}

fn page(error: &str) -> Html<String> {
    Html(PAGE.replace("{{error}}", error))
}

/// Connecting a UDP socket sends nothing, it only selects the local route.
fn lan_ip() -> std::io::Result<IpAddr> {
    let socket = UdpSocket::bind(("0.0.0.0", 0))?;
    socket.connect(("1.1.1.1", 9))?;
    Ok(socket.local_addr()?.ip())
}

fn random_path() -> String {
    let mut rng = rand::rng();
    let code: String = (0..6)
        .map(|_| PATH_CHARS[rng.random_range(0..PATH_CHARS.len())] as char)
        .collect();
    format!("/{code}")
}
