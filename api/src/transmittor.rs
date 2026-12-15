//! WebSocket relay for file transfers.
//!
//! Both browsers keep a WebSocket open to this service. Control messages are JSON text frames;
//! file chunks are binary frames that are forwarded unchanged from the sender's socket to the
//! receiver's socket. Transfer state lives in memory (no Redis polling), so chunks move as fast
//! as the two connections allow. The sender keeps a window of chunks in flight and the receiver
//! acknowledges each one, so slow receivers throttle the sender instead of filling memory.
//!
//! Binary chunk frame (sender → server → receiver):
//! `[16 bytes transfer id (UUID)] [4 bytes chunk index, big-endian] [12 bytes IV] [ciphertext]`

use axum::{
    Extension, Router,
    body::Bytes,
    extract::{
        Path, State,
        ws::{Message, WebSocket, WebSocketUpgrade},
    },
    http::{HeaderMap, HeaderValue, StatusCode, header},
    response::{IntoResponse, Response},
    routing::get,
};
use dashmap::DashMap;
use env_logger::Env;
use futures_util::{SinkExt, StreamExt};
use log::{debug, info, warn};
use redis::aio::ConnectionManager;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::net::SocketAddr;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use tokio::net::TcpListener;
use tokio::sync::mpsc;
use uuid::Uuid;

/// Plaintext bytes per chunk. Must match `CHUNK_SIZE` in the web app's transmittor.js.
const CHUNK_SIZE: usize = 256 * 1024;
/// Transfer id + chunk index + IV.
const CHUNK_HEADER_SIZE: usize = 16 + 4 + 12;
/// AES-GCM tag.
const CHUNK_TAG_SIZE: usize = 16;
const MAX_CHUNK_FRAME_SIZE: usize = CHUNK_HEADER_SIZE + CHUNK_SIZE + CHUNK_TAG_SIZE;
/// Upper bound for a WebSocket message (chunks plus some slack for control messages).
const MAX_MESSAGE_SIZE: usize = MAX_CHUNK_FRAME_SIZE + 1024;
/// Messages queued for one socket. A full queue makes the forwarding side wait (backpressure).
const OUTBOX_SIZE: usize = 64;
/// Transfers a single connection may be part of at the same time (as sender or receiver).
const MAX_TRANSFERS_PER_CONNECTION: usize = 16;

#[derive(Clone)]
struct AppState {
    rcm: ConnectionManager,
    relay: Arc<Relay>,
}

#[derive(Clone)]
struct AllowedOrigins(Arc<Vec<HeaderValue>>);

#[tokio::main]
async fn main() {
    env_logger::Builder::from_env(Env::default().default_filter_or("info")).init();

    dotenvy::dotenv().ok();

    let rcm: ConnectionManager = utils::get_redis_connection_manager()
        .await
        .expect("Error connecting to Redis");
    info!("Connected to Redis");

    let origins = utils::allowed_origins();
    let cors = utils::cors_layer(origins.clone());

    let listener = TcpListener::bind("0.0.0.0:7879").await.unwrap();
    info!("Listening on: {}", listener.local_addr().unwrap());

    let state = AppState {
        rcm,
        relay: Arc::new(Relay::default()),
    };

    let app = Router::new()
        .route("/", get(|| async { StatusCode::OK }))
        .route("/session/{session_id}", get(ws_handler))
        .with_state(state)
        .layer(cors)
        .layer(Extension(AllowedOrigins(Arc::new(origins))))
        .layer(utils::client_ip_source().into_extension());

    axum::serve(
        listener,
        app.into_make_service_with_connect_info::<SocketAddr>(),
    )
    .await
    .expect("Error serving application");
}

async fn ws_handler(
    State(state): State<AppState>,
    Extension(allowed): Extension<AllowedOrigins>,
    headers: HeaderMap,
    Path(session_id): Path<String>,
    ws: WebSocketUpgrade,
) -> Response {
    // CORS doesn't apply to WebSockets, so browsers from other sites must be rejected here.
    if !headers
        .get(header::ORIGIN)
        .is_some_and(|origin| allowed.0.contains(origin))
    {
        return StatusCode::FORBIDDEN.into_response();
    }

    ws.max_message_size(MAX_MESSAGE_SIZE)
        .max_frame_size(MAX_MESSAGE_SIZE)
        .on_upgrade(move |socket| handle_socket(state, session_id, socket))
}

async fn handle_socket(state: AppState, session_id: String, socket: WebSocket) {
    let (mut sink, mut stream) = socket.split();
    let (tx, mut rx) = mpsc::channel::<Message>(OUTBOX_SIZE);
    let conn_id = state.relay.next_conn_id();
    debug!("WebSocket {} opened", conn_id);

    // A separate writer task always drains the outbox, so forwarding into another socket's
    // outbox can never deadlock with that socket forwarding into ours.
    let writer = tokio::spawn(async move {
        while let Some(message) = rx.recv().await {
            if sink.send(message).await.is_err() {
                break;
            }
        }
        let _ = sink.close().await;
    });

    let mut conn = Connection {
        id: conn_id,
        session_id,
        user_id: None,
        tx,
    };

    while let Some(message) = stream.next().await {
        let result = match message {
            Ok(Message::Text(text)) => handle_control(&state, &mut conn, text.as_str()).await,
            Ok(Message::Binary(data)) => handle_chunk(&state.relay, &conn, data).await,
            Ok(Message::Close(_)) => break,
            Ok(_) => Ok(()),
            Err(e) => {
                debug!("WebSocket {} read error: {}", conn_id, e);
                break;
            }
        };

        if let Err(e) = result {
            warn!("WebSocket {}: {}", conn_id, e);
            conn.send_json("error", None, json!({ "message": e })).await;
        }
    }

    state.relay.disconnect(conn_id).await;
    drop(conn);
    let _ = writer.await;
    debug!("WebSocket {} closed", conn_id);
}

struct Connection {
    id: u64,
    session_id: String,
    user_id: Option<String>,
    tx: mpsc::Sender<Message>,
}

impl Connection {
    async fn send_json(&self, command: &str, transfer_id: Option<&str>, data: Value) {
        send_json(&self.tx, command, transfer_id, data).await;
    }
}

#[derive(Serialize)]
struct OutMessage<'a> {
    command: &'a str,
    transfer_id: Option<&'a str>,
    data: Value,
}

async fn send_json(
    tx: &mpsc::Sender<Message>,
    command: &str,
    transfer_id: Option<&str>,
    data: Value,
) {
    let text = serde_json::to_string(&OutMessage {
        command,
        transfer_id,
        data,
    })
    .expect("serializable message");
    let _ = tx.send(Message::Text(text.into())).await;
}

#[derive(Deserialize)]
struct Request {
    jwt: String,
    command: String,
    #[serde(default)]
    data: Value,
}

#[derive(Deserialize)]
struct ReqRequestFile {
    filename: String,
    public_key: String,
}

#[derive(Deserialize)]
struct ReqAccept {
    transfer_id: String,
    public_key: String,
    size: u64,
    chunks: u32,
}

#[derive(Deserialize)]
struct ReqTransfer {
    transfer_id: String,
}

#[derive(Deserialize)]
struct ReqAck {
    transfer_id: String,
    index: u32,
}

#[derive(Deserialize)]
struct ReqCancel {
    transfer_id: String,
    #[serde(default)]
    reason: String,
}

fn parse<T: serde::de::DeserializeOwned>(data: Value) -> Result<T, String> {
    serde_json::from_value(data).map_err(|e| format!("Wrong data format: {}", e))
}

async fn handle_control(state: &AppState, conn: &mut Connection, text: &str) -> Result<(), String> {
    let request: Request =
        serde_json::from_str(text).map_err(|e| format!("Invalid message: {}", e))?;

    let claims = utils::decode_jwt(&request.jwt).map_err(|_| "Invalid JWT.".to_string())?;
    if claims.aud != conn.session_id {
        return Err("JWT belongs to another session.".to_string());
    }

    if request.command == "register" {
        conn.user_id = Some(claims.sub.clone());
        state.relay.register(
            conn.id,
            ConnInfo {
                session_id: conn.session_id.clone(),
                user_id: claims.sub,
                tx: conn.tx.clone(),
            },
        );
        conn.send_json("registered", None, json!({})).await;
        return Ok(());
    }

    let user_id = match &conn.user_id {
        Some(user_id) if *user_id == claims.sub => user_id.clone(),
        Some(_) => return Err("JWT belongs to another user.".to_string()),
        None => return Err("Not registered.".to_string()),
    };

    let relay = &state.relay;
    match request.command.as_str() {
        "request-file" => {
            let data: ReqRequestFile = parse(request.data)?;
            request_file(state, conn, &user_id, data).await
        }
        "accept" => {
            let data: ReqAccept = parse(request.data)?;
            let max_chunks = data.size.div_ceil(CHUNK_SIZE as u64).max(1);
            if data.chunks as u64 != max_chunks {
                return Err("Chunk count doesn't match the file size.".to_string());
            }
            let receiver = relay.accept(conn.id, &data.transfer_id, data.chunks)?;
            send_json(
                &receiver,
                "file-accepted",
                Some(&data.transfer_id),
                json!({
                    "public_key": data.public_key,
                    "size": data.size,
                    "chunks": data.chunks,
                    "chunk_size": CHUNK_SIZE,
                }),
            )
            .await;
            Ok(())
        }
        "ack" => {
            let data: ReqAck = parse(request.data)?;
            let sender = relay.peer_of(conn.id, &data.transfer_id, Role::Receiver)?;
            send_json(
                &sender,
                "ack",
                Some(&data.transfer_id),
                json!({ "index": data.index }),
            )
            .await;
            Ok(())
        }
        "complete" => {
            let data: ReqTransfer = parse(request.data)?;
            let sender = relay.peer_of(conn.id, &data.transfer_id, Role::Receiver)?;
            relay.remove(&data.transfer_id);
            send_json(&sender, "complete", Some(&data.transfer_id), json!({})).await;
            Ok(())
        }
        "cancel" => {
            let data: ReqCancel = parse(request.data)?;
            let peer = relay.peer_of(conn.id, &data.transfer_id, Role::Either)?;
            relay.remove(&data.transfer_id);
            let reason = if data.reason.is_empty() {
                "The transfer was cancelled.".to_string()
            } else {
                data.reason.chars().take(200).collect()
            };
            send_json(
                &peer,
                "transfer-failed",
                Some(&data.transfer_id),
                json!({ "reason": reason }),
            )
            .await;
            Ok(())
        }
        other => Err(format!("Unknown command: {}", other)),
    }
}

async fn request_file(
    state: &AppState,
    conn: &Connection,
    user_id: &str,
    data: ReqRequestFile,
) -> Result<(), String> {
    let fail = |reason: &str| {
        json!({ "filename": data.filename, "reason": reason })
    };
    let session_id = &conn.session_id;
    let rcm = State(state.rcm.clone());

    let files_key = format!("files:{}", session_id);
    let exists = utils::redis_handler::sismember(rcm.clone(), &files_key, &data.filename)
        .await
        .unwrap_or(false);
    if !exists {
        conn.send_json("transfer-failed", None, fail("File not found."))
            .await;
        return Ok(());
    }

    let file_key = format!("files:{}:{}", session_id, data.filename);
    let owner_id = utils::redis_handler::hget(rcm.clone(), &file_key, "owner.id")
        .await
        .unwrap_or_default();
    if owner_id == user_id {
        conn.send_json(
            "transfer-failed",
            None,
            fail("You cannot download your own file."),
        )
        .await;
        return Ok(());
    }

    let transfer_id = Uuid::new_v4().to_string();
    let sender = match state.relay.start(
        &transfer_id,
        session_id,
        &owner_id,
        conn.id,
    ) {
        Ok(sender) => sender,
        Err(reason) => {
            conn.send_json("transfer-failed", None, fail(&reason)).await;
            return Ok(());
        }
    };

    utils::prolong_session(rcm, session_id).await;

    conn.send_json(
        "transfer-started",
        Some(&transfer_id),
        json!({ "filename": data.filename }),
    )
    .await;
    send_json(
        &sender,
        "file-requested",
        Some(&transfer_id),
        json!({ "filename": data.filename, "public_key": data.public_key }),
    )
    .await;
    Ok(())
}

async fn handle_chunk(relay: &Relay, conn: &Connection, data: Bytes) -> Result<(), String> {
    if conn.user_id.is_none() {
        return Err("Not registered.".to_string());
    }
    let (transfer_id, index) = parse_chunk_header(&data)?;
    let receiver = relay.chunk_target(conn.id, &transfer_id, index)?;
    // Waits if the receiver's outbox is full; the sender's window keeps that rare.
    receiver
        .send(Message::Binary(data))
        .await
        .map_err(|_| "Receiver disconnected.".to_string())
}

/// Reads transfer id and chunk index from a binary chunk frame and checks its size.
fn parse_chunk_header(data: &[u8]) -> Result<(String, u32), String> {
    if data.len() < CHUNK_HEADER_SIZE + CHUNK_TAG_SIZE {
        return Err("Chunk too small.".to_string());
    }
    if data.len() > MAX_CHUNK_FRAME_SIZE {
        return Err("Chunk too big.".to_string());
    }
    let transfer_id = Uuid::from_slice(&data[..16])
        .map_err(|_| "Invalid transfer id.".to_string())?
        .to_string();
    let index = u32::from_be_bytes(data[16..20].try_into().unwrap());
    Ok((transfer_id, index))
}

// ---------------------------------------------------------------------------------------------
// In-memory relay state
// ---------------------------------------------------------------------------------------------

struct ConnInfo {
    session_id: String,
    user_id: String,
    tx: mpsc::Sender<Message>,
}

struct Transfer {
    session_id: String,
    sender: u64,
    receiver: u64,
    /// Number of chunks, known once the sender accepted.
    chunks: Option<u32>,
}

#[derive(Clone, Copy, PartialEq)]
enum Role {
    Receiver,
    Either,
}

#[derive(Default)]
struct Relay {
    next_id: AtomicU64,
    conns: DashMap<u64, ConnInfo>,
    transfers: DashMap<String, Transfer>,
}

impl Relay {
    fn next_conn_id(&self) -> u64 {
        self.next_id.fetch_add(1, Ordering::Relaxed) + 1
    }

    fn register(&self, conn_id: u64, info: ConnInfo) {
        self.conns.insert(conn_id, info);
    }

    fn tx_of(&self, conn_id: u64) -> Result<mpsc::Sender<Message>, String> {
        self.conns
            .get(&conn_id)
            .map(|c| c.tx.clone())
            .ok_or_else(|| "The other device disconnected.".to_string())
    }

    fn transfers_of(&self, conn_id: u64) -> usize {
        self.transfers
            .iter()
            .filter(|t| t.sender == conn_id || t.receiver == conn_id)
            .count()
    }

    /// Creates a transfer from the file owner's newest connection in the session to `receiver`.
    /// Returns the sender's outbox.
    fn start(
        &self,
        transfer_id: &str,
        session_id: &str,
        owner_id: &str,
        receiver: u64,
    ) -> Result<mpsc::Sender<Message>, String> {
        if self.transfers_of(receiver) >= MAX_TRANSFERS_PER_CONNECTION {
            return Err("Too many downloads at once. Wait for one to finish.".to_string());
        }
        let sender = self
            .conns
            .iter()
            .filter(|c| c.session_id == session_id && c.user_id == owner_id)
            .map(|c| *c.key())
            .max()
            .ok_or_else(|| "The device that shared this file is offline.".to_string())?;
        if self.transfers_of(sender) >= MAX_TRANSFERS_PER_CONNECTION {
            return Err("The sending device is busy. Try again in a moment.".to_string());
        }
        let tx = self.tx_of(sender)?;
        self.transfers.insert(
            transfer_id.to_string(),
            Transfer {
                session_id: session_id.to_string(),
                sender,
                receiver,
                chunks: None,
            },
        );
        Ok(tx)
    }

    /// Marks a transfer as accepted by its sender. Returns the receiver's outbox.
    fn accept(
        &self,
        conn_id: u64,
        transfer_id: &str,
        chunks: u32,
    ) -> Result<mpsc::Sender<Message>, String> {
        let receiver = {
            let mut transfer = self
                .transfers
                .get_mut(transfer_id)
                .ok_or_else(|| "Unknown transfer.".to_string())?;
            if transfer.sender != conn_id {
                return Err("Not the sender of this transfer.".to_string());
            }
            if transfer.chunks.is_some() {
                return Err("Transfer already accepted.".to_string());
            }
            transfer.chunks = Some(chunks);
            transfer.receiver
        };
        self.tx_of(receiver)
    }

    /// Where a chunk from `conn_id` goes. Only the sender of an accepted transfer may send chunks.
    fn chunk_target(
        &self,
        conn_id: u64,
        transfer_id: &str,
        index: u32,
    ) -> Result<mpsc::Sender<Message>, String> {
        let receiver = {
            let transfer = self
                .transfers
                .get(transfer_id)
                .ok_or_else(|| "Unknown transfer.".to_string())?;
            if transfer.sender != conn_id {
                return Err("Not the sender of this transfer.".to_string());
            }
            match transfer.chunks {
                Some(chunks) if index < chunks => transfer.receiver,
                Some(_) => return Err("Chunk index out of range.".to_string()),
                None => return Err("Transfer not accepted yet.".to_string()),
            }
        };
        self.tx_of(receiver)
    }

    /// The other side of a transfer `conn_id` is part of (in the given role).
    fn peer_of(
        &self,
        conn_id: u64,
        transfer_id: &str,
        role: Role,
    ) -> Result<mpsc::Sender<Message>, String> {
        let peer = {
            let transfer = self
                .transfers
                .get(transfer_id)
                .ok_or_else(|| "Unknown transfer.".to_string())?;
            if transfer.receiver == conn_id {
                transfer.sender
            } else if transfer.sender == conn_id && role == Role::Either {
                transfer.receiver
            } else {
                return Err("Not part of this transfer.".to_string());
            }
        };
        self.tx_of(peer)
    }

    fn remove(&self, transfer_id: &str) {
        self.transfers.remove(transfer_id);
    }

    /// Forgets a connection and fails every transfer it was part of.
    async fn disconnect(&self, conn_id: u64) {
        self.conns.remove(&conn_id);
        let affected: Vec<(String, u64)> = self
            .transfers
            .iter()
            .filter_map(|t| {
                if t.sender == conn_id {
                    Some((t.key().clone(), t.receiver))
                } else if t.receiver == conn_id {
                    Some((t.key().clone(), t.sender))
                } else {
                    None
                }
            })
            .collect();
        for (transfer_id, peer) in affected {
            if let Some((_, transfer)) = self.transfers.remove(&transfer_id) {
                debug!(
                    "Transfer {} in session {} aborted: connection closed",
                    transfer_id, transfer.session_id
                );
            }
            if let Ok(tx) = self.tx_of(peer) {
                send_json(
                    &tx,
                    "transfer-failed",
                    Some(&transfer_id),
                    json!({ "reason": "The other device disconnected." }),
                )
                .await;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn conn(relay: &Relay, session: &str, user: &str) -> (u64, mpsc::Receiver<Message>) {
        let id = relay.next_conn_id();
        let (tx, rx) = mpsc::channel(OUTBOX_SIZE);
        relay.register(
            id,
            ConnInfo {
                session_id: session.to_string(),
                user_id: user.to_string(),
                tx,
            },
        );
        (id, rx)
    }

    fn frame(transfer_id: &str, index: u32, payload_len: usize) -> Vec<u8> {
        let mut data = Uuid::parse_str(transfer_id).unwrap().as_bytes().to_vec();
        data.extend_from_slice(&index.to_be_bytes());
        data.extend_from_slice(&[0u8; 12]);
        data.extend(std::iter::repeat_n(7u8, payload_len + CHUNK_TAG_SIZE));
        data
    }

    #[test]
    fn parses_chunk_header() {
        let id = Uuid::new_v4().to_string();
        let (parsed, index) = parse_chunk_header(&frame(&id, 42, 10)).unwrap();
        assert_eq!(parsed, id);
        assert_eq!(index, 42);
    }

    #[test]
    fn rejects_bad_chunk_sizes() {
        let id = Uuid::new_v4().to_string();
        assert!(parse_chunk_header(&[0u8; 10]).is_err());
        assert!(parse_chunk_header(&frame(&id, 0, CHUNK_SIZE)).is_ok());
        assert!(parse_chunk_header(&frame(&id, 0, CHUNK_SIZE + 1)).is_err());
    }

    #[test]
    fn routes_chunks_only_from_sender_after_accept() {
        let relay = Relay::default();
        let (sender, _srx) = conn(&relay, "s1", "owner");
        let (receiver, _rrx) = conn(&relay, "s1", "guest");
        let (other, _orx) = conn(&relay, "s1", "someone");
        let id = Uuid::new_v4().to_string();

        relay.start(&id, "s1", "owner", receiver).unwrap();
        assert!(relay.chunk_target(sender, &id, 0).is_err(), "not accepted yet");
        assert!(relay.accept(receiver, &id, 2).is_err(), "only the sender accepts");
        relay.accept(sender, &id, 2).unwrap();
        assert!(relay.chunk_target(sender, &id, 1).is_ok());
        assert!(relay.chunk_target(sender, &id, 2).is_err(), "index out of range");
        assert!(relay.chunk_target(receiver, &id, 0).is_err());
        assert!(relay.chunk_target(other, &id, 0).is_err());
        assert!(relay.peer_of(other, &id, Role::Either).is_err());
        assert!(relay.peer_of(sender, &id, Role::Receiver).is_err());
        assert!(relay.peer_of(receiver, &id, Role::Receiver).is_ok());
    }

    #[test]
    fn owner_must_be_online_in_the_same_session() {
        let relay = Relay::default();
        let (_owner_elsewhere, _a) = conn(&relay, "s2", "owner");
        let (receiver, _b) = conn(&relay, "s1", "guest");
        let id = Uuid::new_v4().to_string();
        assert!(relay.start(&id, "s1", "owner", receiver).is_err());
    }

    #[test]
    fn picks_newest_connection_of_owner() {
        let relay = Relay::default();
        let (_old, _a) = conn(&relay, "s1", "owner");
        let (new, _b) = conn(&relay, "s1", "owner");
        let (receiver, _c) = conn(&relay, "s1", "guest");
        let id = Uuid::new_v4().to_string();
        relay.start(&id, "s1", "owner", receiver).unwrap();
        assert_eq!(relay.transfers.get(&id).unwrap().sender, new);
    }

    #[tokio::test]
    async fn disconnect_fails_open_transfers() {
        let relay = Relay::default();
        let (sender, _srx) = conn(&relay, "s1", "owner");
        let (receiver, mut rrx) = conn(&relay, "s1", "guest");
        let id = Uuid::new_v4().to_string();
        relay.start(&id, "s1", "owner", receiver).unwrap();

        relay.disconnect(sender).await;
        assert!(relay.transfers.is_empty());
        match rrx.recv().await.unwrap() {
            Message::Text(text) => {
                let value: Value = serde_json::from_str(text.as_str()).unwrap();
                assert_eq!(value["command"], "transfer-failed");
                assert_eq!(value["transfer_id"], id.as_str());
            }
            _ => panic!("expected a text message"),
        }
    }
}
