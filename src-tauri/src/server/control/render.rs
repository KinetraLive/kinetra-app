//! Render jobs over the Control API (`core::render_jobs`): `POST/GET /api/render`,
//! `GET/DELETE /api/render/{job}` and the frame stream `GET /api/render/{job}/frames`
//! (WebSocket). Behind the same guard as every `/api/*` route, and for this computer only
//! (`403 remote` for any other address, even with LAN access on).
//!
//! Closing: after its last message (`end` or `error`) a stream stays open and keeps reading
//! until the client closes it, the server stops, or the client has sent nothing (text or binary)
//! for [`LINGER`](crate::core::render_jobs::LINGER). A client may still be encoding a long hold
//! when `end` arrives, and its acks keep coming; dropping the connection with them unread makes
//! Windows reset it, and the client loses the unread end of the stream. The render slot is free
//! by then.

use std::net::IpAddr;
use std::time::Duration;

use axum::body::Bytes;
use axum::extract::ws::{CloseFrame, Message, WebSocket, WebSocketUpgrade};
use axum::extract::{Path, Request, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::Json;
use futures_util::SinkExt;
use serde_json::{json, Value};
use tokio::sync::{mpsc, watch};
use tokio::time::{interval_at, timeout_at, Instant, MissedTickBehavior};

use super::{error, gone, peer, Ctl, PING_INTERVAL};
use crate::core::render::Out;
use crate::core::render_jobs::{
    end_json, error_json, hold_json, warning_json, Ended, JobError, Link, Refusal, Started,
};
use crate::core::state::AppState;

/// The largest job a client may send (a long graphic's events).
pub const BODY_MAX: usize = 16 * 1024 * 1024;

/// Largest message a stream client may send (acks).
const ACK_MAX: usize = 1024;

/// How long Kinetra waits for the client's answer to its own close.
const CLOSE_WAIT: Duration = Duration::from_secs(5);

fn refusal(r: &Refusal) -> Response {
    let status = StatusCode::from_u16(r.status()).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR);
    error(status, r.code, &r.message)
}

fn failed() -> Response {
    error(
        StatusCode::INTERNAL_SERVER_ERROR,
        "failed",
        "Something went wrong in Kinetra.",
    )
}

/// Whether `ip` is this computer (IPv4-mapped IPv6 addresses too).
pub fn is_local(ip: IpAddr) -> bool {
    ip.to_canonical().is_loopback()
}

/// The checks every render route makes after the guard: this computer, and a computer that can
/// render. The state, or the answer.
fn checks(ctl: &Ctl, req: &Request) -> Result<AppState, Box<Response>> {
    if !is_local(peer(req.extensions())) {
        return Err(Box::new(error(
            StatusCode::FORBIDDEN,
            "remote",
            "Render jobs are for this computer only.",
        )));
    }
    let Some(st) = ctl.weak.upgrade() else {
        return Err(Box::new(gone()));
    };
    if !st.render_available() {
        return Err(Box::new(error(
            StatusCode::NOT_IMPLEMENTED,
            "unsupported",
            "Graphics need Kinetra on Windows or macOS: this computer can't render them.",
        )));
    }
    Ok(st)
}

fn not_found() -> Response {
    error(StatusCode::NOT_FOUND, "not_found", "No such render job.")
}

pub(super) async fn submit(State(ctl): State<Ctl>, req: Request) -> Response {
    let st = match checks(&ctl, &req) {
        Ok(st) => st,
        Err(r) => return *r,
    };
    let body: Bytes = match axum::body::to_bytes(req.into_body(), BODY_MAX).await {
        Ok(b) => b,
        Err(_) => return error(StatusCode::PAYLOAD_TOO_LARGE, "invalid", "Too large."),
    };
    match tokio::task::spawn_blocking(move || st.render_submit(&body)).await {
        Ok(Ok(view)) => (StatusCode::ACCEPTED, Json(view)).into_response(),
        Ok(Err(r)) => refusal(&r),
        Err(_) => failed(),
    }
}

pub(super) async fn list(State(ctl): State<Ctl>, req: Request) -> Response {
    match checks(&ctl, &req) {
        Ok(st) => Json(json!({"jobs": st.render_list()})).into_response(),
        Err(r) => *r,
    }
}

pub(super) async fn view(State(ctl): State<Ctl>, Path(id): Path<String>, req: Request) -> Response {
    match checks(&ctl, &req) {
        Ok(st) => st
            .render_job(&id)
            .map_or_else(not_found, |v| Json(v).into_response()),
        Err(r) => *r,
    }
}

pub(super) async fn cancel(
    State(ctl): State<Ctl>,
    Path(id): Path<String>,
    req: Request,
) -> Response {
    match checks(&ctl, &req) {
        Ok(st) => st
            .render_cancel(&id)
            .map_or_else(not_found, |v| Json(v).into_response()),
        Err(r) => *r,
    }
}

/// `GET /api/render/{job}/frames`: one stream per job. The job waits for its turn (one renders
/// at a time), then renders while the stream is open.
pub(super) async fn frames(
    State(ctl): State<Ctl>,
    Path(id): Path<String>,
    ws: WebSocketUpgrade,
    req: Request,
) -> Response {
    let st = match checks(&ctl, &req) {
        Ok(st) => st,
        Err(r) => return *r,
    };
    let started = match st.render_take(&id) {
        None => return not_found(),
        Some(Err(r)) => return refusal(&r),
        Some(Ok(s)) => s,
    };
    ws.max_message_size(ACK_MAX)
        .on_upgrade(move |socket| stream(socket, ctl, st, started))
}

async fn close(socket: &mut WebSocket, code: u16, reason: &str) {
    let _ = socket
        .send(Message::Close(Some(CloseFrame {
            code,
            reason: reason.into(),
        })))
        .await;
}

fn stream_closed() -> Ended {
    Ended::Failed(JobError {
        code: "stream".into(),
        message: "The frame stream closed before the job ended.".into(),
    })
}

/// What the client sent: an ack moves the credit; a close (or a broken socket) ends the stream.
/// `true` while the stream is open.
fn client_message(m: Option<Result<Message, axum::Error>>, link: &Link) -> bool {
    match m {
        Some(Ok(Message::Text(t))) => {
            if let Ok(v) = serde_json::from_str::<Value>(t.as_str()) {
                if v["t"] == "ack" {
                    if let Some(f) = v["frame"].as_u64() {
                        link.ack(f);
                    }
                }
            }
            true
        }
        Some(Ok(Message::Close(_))) | Some(Err(_)) | None => false,
        Some(Ok(_)) => true,
    }
}

async fn stream(mut socket: WebSocket, ctl: Ctl, st: AppState, started: Started) {
    let mut shutdown = ctl.shutdown.clone();
    let id = started.id.clone();
    let link = started.link.clone();

    // Wait for the slot, watching the socket (a close fails the job) and a cancel.
    let wait_cancel = async {
        while !link.cancelled() {
            tokio::time::sleep(std::time::Duration::from_millis(100)).await;
        }
    };
    tokio::pin!(wait_cancel);
    // One future for the whole wait: the fair mutex keeps its place in the queue.
    let turn = st.render_slot().lock();
    tokio::pin!(turn);
    let guard = loop {
        tokio::select! {
            g = &mut turn => break Some(g),
            m = socket.recv() => {
                if !client_message(m, &link) {
                    st.render_ended(&id, &stream_closed());
                    return;
                }
            }
            _ = &mut wait_cancel => break None,
            _ = shutdown.changed() => {
                link.cancel();
                st.render_ended(&id, &stream_closed());
                return close(&mut socket, 1001, "server stopping").await;
            }
        }
    };
    if guard.is_none() || link.cancelled() {
        st.render_ended(&id, &Ended::Cancelled);
        return close(&mut socket, 1000, "cancelled").await;
    }
    st.render_started(&id);

    let (tx, mut rx) = mpsc::unbounded_channel::<Out>();
    let info = started.info.clone();
    let runner = {
        let st = st.clone();
        tokio::task::spawn_blocking(move || {
            let mut send = |o: Out| tx.send(o).is_ok();
            st.render_run(&started, &mut send)
        })
    };
    let mut ping = interval_at(Instant::now() + PING_INTERVAL, PING_INTERVAL);
    ping.set_missed_tick_behavior(MissedTickBehavior::Delay);
    let mut open = true;
    loop {
        tokio::select! {
            out = rx.recv() => {
                let Some(out) = out else { break };
                if !open {
                    continue;
                }
                let msg = match out {
                    Out::Png(b) => Message::Binary(b.into()),
                    Out::Hold { until } => Message::Text(hold_json(until).into()),
                    Out::Warning { frame, message } => {
                        Message::Text(warning_json(frame, &message).into())
                    }
                    Out::End { frames } => Message::Text(end_json(frames, &info).into()),
                };
                if socket.send(msg).await.is_err() {
                    open = false;
                    link.cancel();
                }
            }
            m = socket.recv(), if open => {
                if !client_message(m, &link) {
                    open = false;
                    link.cancel();
                }
            }
            _ = ping.tick(), if open => {
                if socket.send(Message::Ping(Bytes::new())).await.is_err() {
                    open = false;
                    link.cancel();
                }
            }
            _ = shutdown.changed() => {
                link.cancel();
                if open {
                    close(&mut socket, 1001, "server stopping").await;
                }
                open = false;
            }
        }
    }
    let ended = runner.await.unwrap_or_else(|_| {
        Ended::Failed(JobError {
            code: "failed".into(),
            message: "The render stopped unexpectedly.".into(),
        })
    });
    // A stream that went away fails the job, whatever the render thread made of it.
    let ended = match ended {
        Ended::Done { .. } => ended,
        _ if !open => stream_closed(),
        e => e,
    };
    st.render_ended(&id, &ended);
    // The next job, a project switch and quitting don't wait for this client.
    drop(guard);
    let limit = st.render_linger();
    if !open {
        return;
    }
    let closed_by_us = match &ended {
        Ended::Failed(e) => {
            if socket
                .send(Message::Text(error_json(&e.code, &e.message).into()))
                .await
                .is_err()
            {
                return;
            }
            false
        }
        // `end` went out with the frames; the client closes once it has read everything.
        Ended::Done { .. } => false,
        // Nothing more to read: say so, then still read until the client answers.
        Ended::Cancelled => {
            close(&mut socket, 1000, "cancelled").await;
            true
        }
    };
    linger(socket, shutdown, ping, limit, closed_by_us).await;
}

/// After the last message: keeps reading (acks, anything) until the client closes, the server
/// stops, or `limit` passes without a text or binary message from the client (each one starts
/// it again; pongs don't count). Pings go on meanwhile, until Kinetra has sent its close.
async fn linger(
    mut socket: WebSocket,
    mut shutdown: watch::Receiver<bool>,
    mut ping: tokio::time::Interval,
    limit: Duration,
    mut closed_by_us: bool,
) {
    let mut deadline = Instant::now() + if closed_by_us { CLOSE_WAIT } else { limit };
    loop {
        tokio::select! {
            m = timeout_at(deadline, socket.recv()) => match m {
                Err(_) => {
                    if closed_by_us {
                        return;
                    }
                    // Quiet for `limit`: close, and give the client a moment to answer.
                    close(&mut socket, 1000, "idle").await;
                    closed_by_us = true;
                    deadline = Instant::now() + CLOSE_WAIT;
                }
                Ok(Some(Ok(Message::Text(_) | Message::Binary(_)))) => {
                    if !closed_by_us {
                        deadline = Instant::now() + limit;
                    }
                }
                Ok(Some(Ok(Message::Ping(_) | Message::Pong(_)))) => {}
                Ok(Some(Ok(Message::Close(_))) | Some(Err(_)) | None) => {
                    // Sends the close answer tungstenite queued (nothing if it's gone).
                    let _ = SinkExt::close(&mut socket).await;
                    return;
                }
            },
            _ = ping.tick(), if !closed_by_us => {
                if socket.send(Message::Ping(Bytes::new())).await.is_err() {
                    return;
                }
            }
            _ = shutdown.changed() => {
                if !closed_by_us {
                    close(&mut socket, 1001, "server stopping").await;
                }
                return;
            }
        }
    }
}
