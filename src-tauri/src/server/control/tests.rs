//! The Control API over a real socket: the guard, REST, the WebSocket session, kicks and limits.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use futures_util::{SinkExt, StreamExt};
use serde_json::{json, Value};
use tokio::net::TcpStream;
use tokio::sync::oneshot;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::http::HeaderValue;
use tokio_tungstenite::tungstenite::protocol::frame::coding::CloseCode;
use tokio_tungstenite::tungstenite::Message as WsMsg;
use tokio_tungstenite::{MaybeTlsStream, WebSocketStream};

use super::*;
use crate::core::events::EventSink;
use crate::core::model::{NewScreen, Rect, ScreenLayer, ScreenLayerKind, TemplateSource};
use crate::core::protocol::Fields;
use crate::core::secrets::MemorySecrets;
use crate::core::state::AppState;
use crate::server::{serve_with, AssetDir};

struct Rec;

impl EventSink for Rec {
    fn emit(&self, _event: &str, _payload: Value) {}
}

type Ws = WebSocketStream<MaybeTlsStream<TcpStream>>;

struct Env {
    _tmp: tempfile::TempDir,
    rt: tokio::runtime::Runtime,
    st: AppState,
    screen: String,
    base: String,
    token: String,
    stop: Mutex<Option<oneshot::Sender<()>>>,
    http: reqwest::Client,
}

/// A project with screen "Main" holding lower third `l1`, the Control API on, and a server on a
/// free port with the control routes.
fn env() -> Env {
    crate::server::install_font_digest_for_tests();
    let tmp = tempfile::tempdir().unwrap();
    let st = AppState::load_with_debounce(
        tmp.path().join("config"),
        Arc::new(Rec),
        Duration::from_millis(20),
    )
    .unwrap();
    st.set_content_flush_delay(Duration::from_secs(60));
    let mut prefs = st.prefs();
    prefs.backup.enabled = false;
    st.set_prefs(prefs);
    st.set_control_api_secrets(Arc::new(MemorySecrets::default()));
    let rt = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .unwrap();
    st.live().set_runtime(rt.handle().clone());
    st.create_project(tmp.path(), "Nordlys Live").unwrap();
    let dir = st.project_dir().unwrap();
    let lt = st
        .templates()
        .create(
            &dir,
            "lower-third",
            &TemplateSource::Preset {
                preset_id: "lower-third".into(),
            },
        )
        .unwrap()
        .id;
    let mut doc = st
        .create_screen(&NewScreen {
            name: "Main".into(),
            width: 1920,
            height: 1080,
            background: "transparent".into(),
        })
        .unwrap()
        .doc;
    doc.meta.layers.push(ScreenLayer {
        id: "l1".into(),
        name: "Lower third".into(),
        rect: Rect {
            x: 0,
            y: 0,
            w: 1920,
            h: 1080,
        },
        kind: ScreenLayerKind::Template {
            template_id: lt,
            fields: Fields::new(),
            vars: Fields::new(),
            bindings: Default::default(),
            variant: None,
            sizing: None,
            opacity: None,
        },
        anchor: None,
    });
    let screen = st.save_screen(doc).unwrap().doc.id;
    st.control_api_set_enabled(true).unwrap();
    let token = st.control_api_token().unwrap();

    let listener = rt
        .block_on(tokio::net::TcpListener::bind("127.0.0.1:0"))
        .unwrap();
    let base = format!("127.0.0.1:{}", listener.local_addr().unwrap().port());
    let (stop, stop_rx) = oneshot::channel::<()>();
    let hub = st.live().clone();
    let extra = routes(&st);
    rt.spawn(async move {
        let shutdown = async move {
            let _ = stop_rx.await;
        };
        let _ = serve_with(listener, hub, AssetDir::default(), Some(extra), shutdown).await;
    });
    Env {
        _tmp: tmp,
        rt,
        st,
        screen,
        base,
        token,
        stop: Mutex::new(Some(stop)),
        http: reqwest::Client::new(),
    }
}

impl Env {
    fn key(&self) -> String {
        format!("{}.l1", self.screen)
    }

    fn on_air(&self) -> bool {
        self.st
            .live()
            .layer_view(&self.screen, "l1")
            .unwrap()
            .on_air
    }

    /// A request with the right token; `(status, body)`.
    fn req(&self, method: reqwest::Method, path: &str, body: Option<Value>) -> (u16, Value) {
        self.req_with(method, path, body, Some(&self.token), None)
    }

    fn req_with(
        &self,
        method: reqwest::Method,
        path: &str,
        body: Option<Value>,
        token: Option<&str>,
        origin: Option<&str>,
    ) -> (u16, Value) {
        self.rt.block_on(async {
            let mut r = self
                .http
                .request(method, format!("http://{}{path}", self.base));
            if let Some(t) = token {
                r = r.header("Authorization", format!("Bearer {t}"));
            }
            if let Some(o) = origin {
                r = r.header("Origin", o);
            }
            if let Some(b) = body {
                r = r
                    .header("Content-Type", "application/json")
                    .body(b.to_string());
            }
            let res = r.send().await.unwrap();
            let status = res.status().as_u16();
            let text = res.text().await.unwrap();
            (status, serde_json::from_str(&text).unwrap_or(Value::Null))
        })
    }

    fn post(&self, path: &str) -> (u16, Value) {
        self.req(reqwest::Method::POST, path, None)
    }

    /// Opens `/api/control` with the token (and the subprotocol); `Err` = the HTTP status.
    fn connect(&self, token: &str) -> Result<Ws, u16> {
        self.rt.block_on(async {
            let mut req = format!("ws://{}/api/control", self.base)
                .into_client_request()
                .unwrap();
            let h = req.headers_mut();
            h.insert(
                "Authorization",
                HeaderValue::from_str(&format!("Bearer {token}")).unwrap(),
            );
            h.insert(
                "Sec-WebSocket-Protocol",
                HeaderValue::from_static(SUBPROTOCOL),
            );
            match tokio_tungstenite::connect_async(req).await {
                Ok((ws, res)) => {
                    assert_eq!(
                        res.headers()
                            .get("sec-websocket-protocol")
                            .and_then(|v| v.to_str().ok()),
                        Some(SUBPROTOCOL)
                    );
                    Ok(ws)
                }
                Err(tokio_tungstenite::tungstenite::Error::Http(r)) => Err(r.status().as_u16()),
                Err(e) => panic!("{e}"),
            }
        })
    }

    fn send(&self, ws: &mut Ws, v: Value) {
        self.rt
            .block_on(ws.send(WsMsg::Text(v.to_string().into())))
            .unwrap();
    }

    /// The next text message (pings skipped), or the close code.
    fn recv(&self, ws: &mut Ws) -> Result<Value, Option<u16>> {
        self.rt.block_on(async {
            loop {
                let m = tokio::time::timeout(Duration::from_secs(5), ws.next())
                    .await
                    .expect("a message in time");
                match m {
                    Some(Ok(WsMsg::Text(t))) => return Ok(serde_json::from_str(&t).unwrap()),
                    Some(Ok(WsMsg::Close(f))) => return Err(f.map(|f| u16::from(f.code))),
                    Some(Ok(_)) => continue,
                    Some(Err(_)) | None => return Err(None),
                }
            }
        })
    }

    fn hello(&self) -> (Ws, Value) {
        let mut ws = self.connect(&self.token).unwrap();
        self.send(
            &mut ws,
            json!({"t": "hello", "protocol": 1, "client": "test/1.0"}),
        );
        let w = self.recv(&mut ws).unwrap();
        assert_eq!(w["t"], "welcome", "{w}");
        let snap = self.recv(&mut ws).unwrap();
        assert_eq!(snap["t"], "snapshot", "{snap}");
        (ws, snap)
    }

    /// The next message that isn't a diff.
    fn recv_skipping_diffs(&self, ws: &mut Ws) -> Result<Value, Option<u16>> {
        loop {
            let v = self.recv(ws)?;
            if v["t"] != "diff" {
                return Ok(v);
            }
        }
    }
}

#[test]
fn the_guard_refuses_browsers_wrong_tokens_and_a_switched_off_api() {
    let e = env();
    let get = reqwest::Method::GET;
    // A browser page (any Origin), even with the right token.
    let (s, b) = e.req_with(
        get.clone(),
        "/api/state",
        None,
        Some(&e.token),
        Some("http://evil.example"),
    );
    assert_eq!((s, b["code"].clone()), (403, json!("origin")));
    // No token, a wrong one, another scheme.
    let (s, b) = e.req_with(get.clone(), "/api/state", None, None, None);
    assert_eq!((s, b["code"].clone()), (401, json!("token")));
    let (s, _) = e.req_with(get.clone(), "/api/state", None, Some("kt_wrong"), None);
    assert_eq!(s, 401);
    // The right one.
    let (s, b) = e.req(get.clone(), "/api/state", None);
    assert_eq!(s, 200);
    assert_eq!(b["state"]["layers"][e.key()]["on_air"], false);
    // Off: 503 with a code clients can explain.
    e.st.control_api_set_enabled(false).unwrap();
    let (s, b) = e.req(get.clone(), "/api/state", None);
    assert_eq!((s, b["code"].clone()), (503, json!("disabled")));
    e.st.control_api_set_enabled(true).unwrap();
    // Ten wrong tokens in a minute lock the IP out, the right token included.
    for _ in 0..8 {
        e.req_with(get.clone(), "/api/state", None, Some("kt_wrong"), None);
    }
    let (s, b) = e.req(get.clone(), "/api/state", None);
    assert_eq!((s, b["code"].clone()), (429, json!("rate_limited")));
    // The WebSocket goes through the same guard.
    assert_eq!(e.connect(&e.token).unwrap_err(), 429);
}

#[test]
fn rest_routes_run_commands() {
    let e = env();
    let s = e.screen.clone();
    assert_eq!(e.post(&format!("/api/layers/{s}/l1/take")).0, 200);
    assert!(e.on_air());
    assert_eq!(e.post(&format!("/api/layers/{s}/l1/clear")).0, 200);
    assert!(!e.on_air());
    assert_eq!(e.post(&format!("/api/layers/{s}/l1/toggle")).0, 200);
    assert!(e.on_air());
    assert_eq!(e.post(&format!("/api/screens/{s}/clear")).0, 200);
    assert!(!e.on_air());

    let tree = e.st.control_api_tree();
    let tid = tree["layers"][e.key()]["template"].as_str().unwrap();
    let key = tree["templates"][tid]["fields"]
        .as_array()
        .unwrap()
        .iter()
        .find(|f| f["type"] == "text")
        .unwrap()["key"]
        .as_str()
        .unwrap()
        .to_string();
    let (st, b) = e.req(
        reqwest::Method::PATCH,
        &format!("/api/layers/{s}/l1/fields"),
        Some(json!({"values": {&key: "Ingrid Vale"}, "take": true})),
    );
    assert_eq!((st, b), (200, json!({"ok": true})));
    let view = e.st.live().layer_view(&e.screen, "l1").unwrap();
    assert!(view.on_air);
    assert_eq!(view.fields[&key], "Ingrid Vale");

    // The generic route takes any command.
    let (st, _) = e.req(
        reqwest::Method::POST,
        "/api/command",
        Some(json!({"action": "clear", "args": {"layer": e.key()}})),
    );
    assert_eq!(st, 200);
    assert!(!e.on_air());
    assert_eq!(e.post("/api/clear-all").0, 200);
    assert_eq!(e.post("/api/panic").0, 200);

    // Refusals map to HTTP statuses.
    assert_eq!(e.post(&format!("/api/layers/{s}/nope/take")).0, 404);
    assert_eq!(e.post(&format!("/api/layers/{s}/l1/dance")).0, 404);
    assert_eq!(e.post("/api/cues/next").0, 404);
    assert_eq!(e.post("/api/cues/nope/run").0, 404);
    assert_eq!(e.post("/api/sources/nope/next").0, 404);
    assert_eq!(e.post(&format!("/api/screens/{s}/nope")).0, 404);
    let (st, b) = e.req(
        reqwest::Method::PATCH,
        &format!("/api/layers/{s}/l1/fields"),
        Some(json!({"values": {}})),
    );
    assert_eq!((st, b["code"].clone()), (400, json!("invalid")));
    let (st, _) = e.rt.block_on(async {
        let r = e
            .http
            .post(format!("http://{}/api/command", e.base))
            .header("Authorization", format!("Bearer {}", e.token))
            .body("not json")
            .send()
            .await
            .unwrap();
        (r.status().as_u16(), ())
    });
    assert_eq!(st, 400);
    let (st, b) = e.req(
        reqwest::Method::POST,
        "/api/command",
        Some(json!({"action": "studio_take", "args": {"screen": s}})),
    );
    assert_eq!((st, b["code"].clone()), (409, json!("not_studio")));
}

#[test]
fn websocket_snapshot_diffs_commands_and_resync() {
    let e = env();
    let (mut ws, snap) = e.hello();
    assert_eq!(snap["state"]["layers"][e.key()]["on_air"], false);
    assert_eq!(e.st.control_api_view().clients[0].name, "test/1.0");
    assert_eq!(e.st.control_api_view().clients[0].addr, "127.0.0.1");

    // A change from elsewhere arrives as a diff.
    e.st.live().show(&e.screen, "l1").unwrap();
    let d = e.recv(&mut ws).unwrap();
    assert_eq!(d["t"], "diff");
    let path = format!("/layers/{}/on_air", e.key());
    assert!(d["ops"]
        .as_array()
        .unwrap()
        .iter()
        .any(|o| o["path"] == path && o["value"] == true));

    // A command: its result, and the diff it caused names it.
    e.send(
        &mut ws,
        json!({"t": "command", "corr": "c1", "action": "clear", "args": {"layer": e.key()}}),
    );
    let mut got_result = false;
    let mut got_cause = false;
    while !(got_result && got_cause) {
        let m = e.recv(&mut ws).unwrap();
        match m["t"].as_str() {
            Some("result") => {
                assert_eq!(m, json!({"t": "result", "corr": "c1", "ok": true}));
                got_result = true;
            }
            Some("diff") if m["cause"] == "c1" => got_cause = true,
            _ => {}
        }
    }
    assert!(!e.on_air());

    // A refused command.
    e.send(
        &mut ws,
        json!({"t": "command", "corr": "c2", "action": "take", "args": {"layer": "x.y"}}),
    );
    let r = e.recv_skipping_diffs(&mut ws).unwrap();
    assert_eq!(r["corr"], "c2");
    assert_eq!(r["ok"], false);
    assert_eq!(r["code"], "not_found");

    // Resync: a snapshot of the current tree.
    e.send(&mut ws, json!({"t": "resync"}));
    let s = e.recv_skipping_diffs(&mut ws).unwrap();
    assert_eq!(s["t"], "snapshot");
    assert_eq!(s["state"], e.st.control_api_tree());

    // Garbage closes with 4400.
    e.send(&mut ws, json!({"t": "dance"}));
    assert_eq!(
        e.recv_skipping_diffs(&mut ws),
        Err(Some(close::BAD_MESSAGE))
    );
}

#[test]
fn a_session_needs_hello_first() {
    let e = env();
    let mut ws = e.connect(&e.token).unwrap();
    e.send(
        &mut ws,
        json!({"t": "command", "corr": "x", "action": "panic"}),
    );
    assert_eq!(e.recv(&mut ws), Err(Some(close::BAD_MESSAGE)));
    assert!(e.st.control_api_view().clients.is_empty());
}

#[test]
fn kicks_close_with_their_codes() {
    let e = env();
    let (mut a, _) = e.hello();
    let (mut b, _) = e.hello();
    let id = e.st.control_api_view().clients[0].id;
    e.st.control_api_disconnect(id);
    assert_eq!(
        e.recv_skipping_diffs(&mut a),
        Err(Some(close::DISCONNECTED))
    );
    e.st.control_api_regenerate_token().unwrap();
    assert_eq!(
        e.recv_skipping_diffs(&mut b),
        Err(Some(close::TOKEN_CHANGED))
    );
    // The old token no longer opens a connection.
    assert_eq!(e.connect(&e.token).unwrap_err(), 401);

    let token = e.st.control_api_token().unwrap();
    let mut c = e.connect(&token).unwrap();
    e.send(&mut c, json!({"t": "hello", "protocol": 1, "client": "c"}));
    assert_eq!(e.recv(&mut c).unwrap()["t"], "welcome");
    // The snapshot always follows; read it first so the close is the next message.
    assert_eq!(e.recv(&mut c).unwrap()["t"], "snapshot");
    e.st.control_api_set_enabled(false).unwrap();
    assert_eq!(e.recv_skipping_diffs(&mut c), Err(Some(close::TURNED_OFF)));
    wait_until("clients gone", || {
        e.st.control_api_view().clients.is_empty()
    });
    wait_until("feed gone", || e.st.control_api_tasks() == 0);
}

#[test]
fn the_server_stopping_closes_sessions() {
    let e = env();
    let (mut ws, _) = e.hello();
    if let Some(stop) = e.stop.lock().unwrap().take() {
        let _ = stop.send(());
    }
    assert_eq!(e.recv_skipping_diffs(&mut ws), Err(Some(close::GOING_AWAY)));
}

#[test]
fn at_most_eight_clients_and_commands_are_limited() {
    let e = env();
    let mut all: Vec<Ws> = (0..CLIENTS_MAX).map(|_| e.hello().0).collect();
    assert_eq!(e.connect(&e.token).unwrap_err(), 503);
    // A burst over the per-second limit: some are refused with `rate_limited`, none lost.
    let ws = &mut all[0];
    let n = COMMANDS_PER_SEC as usize + 20;
    for i in 0..n {
        e.send(
            ws,
            json!({"t": "command", "corr": format!("r{i}"), "action": "take", "args": {"layer": "x.y"}}),
        );
    }
    let mut results = Vec::new();
    while results.len() < n {
        let m = e.recv_skipping_diffs(ws).unwrap();
        if m["t"] == "result" {
            results.push(m["code"].as_str().unwrap_or("ok").to_string());
        }
    }
    let limited = results.iter().filter(|c| *c == "rate_limited").count();
    let busy = results.iter().filter(|c| *c == "busy").count();
    let ran = results.iter().filter(|c| *c == "not_found").count();
    assert!(limited >= 20, "{limited} rate limited");
    assert_eq!(limited + busy + ran, n);
    assert!(ran >= 1);
}

#[test]
fn closing_the_last_socket_ends_the_feed() {
    let e = env();
    let (mut ws, _) = e.hello();
    assert_eq!(e.st.control_api_tasks(), 1);
    e.rt.block_on(ws.close(None)).unwrap();
    wait_until("feed gone", || e.st.control_api_tasks() == 0);
    assert!(e.st.control_api_view().clients.is_empty());
}

fn wait_until(what: &str, mut f: impl FnMut() -> bool) {
    let deadline = std::time::Instant::now() + Duration::from_secs(8);
    while !f() {
        assert!(
            std::time::Instant::now() < deadline,
            "timed out waiting for {what}"
        );
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn close_codes_are_application_codes() {
    // The codes the app sends are in the private range a client can tell apart.
    for c in [
        close::BAD_MESSAGE,
        close::TOKEN_CHANGED,
        close::DISCONNECTED,
        close::CLIENT_LIMIT,
        close::TURNED_OFF,
    ] {
        assert!((4000..5000).contains(&c));
        assert!(matches!(CloseCode::from(c), CloseCode::Library(_)));
    }
}

#[test]
fn the_flow_route_fires_the_api_call_trigger() {
    use crate::core::model::{FlowEdge, FlowNode, NewFlow, NodeKind, PortRef, Retrigger, WireKind};
    let e = env();
    let n = |id: &str, kind| FlowNode {
        id: id.into(),
        position: Default::default(),
        kind,
    };
    let flow =
        e.st.create_flow(NewFlow {
            name: "Goal".into(),
            armed: true,
            retrigger: Retrigger::Restart,
            origin: None,
            nodes: vec![
                n("r", NodeKind::Rest {}),
                n(
                    "t",
                    NodeKind::Take {
                        screen_id: e.screen.clone(),
                        layer_id: "l1".into(),
                        for_ms: None,
                    },
                ),
            ],
            edges: vec![FlowEdge {
                id: "e1".into(),
                from: PortRef {
                    node: "r".into(),
                    port: "fired".into(),
                },
                to: PortRef {
                    node: "t".into(),
                    port: "in".into(),
                },
                kind: WireKind::Event,
            }],
        })
        .unwrap()
        .flow
        .id;
    let (s, b) = e.req(
        reqwest::Method::POST,
        &format!("/api/flows/{flow}/run"),
        Some(json!({"value": "Home 2–1"})),
    );
    assert_eq!((s, b), (200, json!({"ok": true})));
    wait_until("on air", || e.on_air());
    // No body is fine too; unknown and disarmed flows have their own statuses.
    assert_eq!(e.post(&format!("/api/flows/{flow}/run")).0, 200);
    assert_eq!(e.post("/api/flows/nope/run").0, 404);
    e.st.set_flow_armed(&flow, false).unwrap();
    let (s, b) = e.post(&format!("/api/flows/{flow}/run"));
    assert_eq!((s, b["code"].clone()), (409, json!("disarmed")));
}

/// Messages up to and including the first one with `t` (diffs, results and others skipped).
fn recv_until(e: &Env, ws: &mut Ws, t: &str) -> Value {
    loop {
        let v = e.recv(ws).unwrap();
        if v["t"] == t {
            return v;
        }
    }
}

#[test]
fn the_as_run_stream_subscribe_replay_and_clock() {
    let e = env();
    let mut ws = e.connect(&e.token).unwrap();
    e.send(
        &mut ws,
        json!({"t": "hello", "protocol": 1, "client": "edit/1.0"}),
    );
    let w = e.recv(&mut ws).unwrap();
    assert_eq!(w["t"], "welcome");
    assert!(w["features"]
        .as_array()
        .unwrap()
        .iter()
        .any(|f| f == "as_run"));
    assert_eq!(w["project"]["name"], "Nordlys Live");
    let pid = w["project"]["id"].as_str().unwrap().to_string();
    assert_eq!(pid.len(), 36, "the project's id: {pid}");
    let run = w["run_id"].as_str().unwrap().to_string();
    assert!(w["outputs"]
        .as_array()
        .unwrap()
        .iter()
        .any(|o| o["kind"] == "browser" && o["delay_us"].is_null()));
    assert_eq!(e.recv(&mut ws).unwrap()["t"], "snapshot");

    // Clock: answered at once.
    e.send(&mut ws, json!({"t": "clock", "corr": "k1"}));
    let c = recv_until(&e, &mut ws, "clock");
    assert_eq!(c["corr"], "k1");
    assert!(c["at_us"].as_u64().unwrap() > 1_700_000_000_000_000);
    assert!(c["mono_us"].as_u64().is_some());

    // Not subscribed: a take sends no as-run message.
    e.st.live().show(&e.screen, "l1").unwrap();
    e.st.live().hide(&e.screen, "l1").unwrap();

    e.send(
        &mut ws,
        json!({"t": "subscribe", "stream": "as_run", "since": null}),
    );
    let s = recv_until(&e, &mut ws, "subscribed");
    assert_eq!(s["stream"], "as_run");
    assert_eq!(s["run_id"], run.as_str());
    assert_eq!(s["project"]["id"], pid.as_str());
    assert_eq!(s["gap"], false);
    assert_eq!(
        s["next"], 3,
        "the two events before the subscription were recorded"
    );
    assert_eq!(s["on_air"], json!([]));

    // A take through the API: `in`, cause `api`.
    e.send(
        &mut ws,
        json!({"t": "command", "corr": "c1", "action": "take", "args": {"layer": e.key()}}),
    );
    let ev = recv_until(&e, &mut ws, "as_run");
    assert_eq!(ev["kind"], "in");
    assert_eq!(ev["seq"], 3);
    assert_eq!(ev["layer"], e.key().as_str());
    assert_eq!(ev["layer_name"], "Lower third");
    assert_eq!(ev["cause"], "api");
    assert!(ev["template"].as_str().is_some());
    assert_eq!(ev["template_rev"].as_str().map(str::len), Some(16));
    drop(ws);

    // Away: the operator clears it. Back with `since`: exactly the missed event.
    e.st.live().hide(&e.screen, "l1").unwrap();
    let mut ws = e.connect(&e.token).unwrap();
    e.send(
        &mut ws,
        json!({"t": "hello", "protocol": 1, "client": "edit/1.0"}),
    );
    e.send(
        &mut ws,
        json!({"t": "subscribe", "stream": "as_run", "since": {"run_id": run, "seq": 3}}),
    );
    let s = recv_until(&e, &mut ws, "subscribed");
    assert_eq!(s["gap"], false);
    let ev = recv_until(&e, &mut ws, "as_run");
    assert_eq!(
        (ev["seq"].as_u64(), ev["kind"].as_str()),
        (Some(4), Some("out"))
    );
    assert_eq!(ev["cause"], "operator");

    // Another run's id: a gap.
    e.send(
        &mut ws,
        json!({"t": "subscribe", "stream": "as_run", "since": {"run_id": "older0run", "seq": 1}}),
    );
    assert_eq!(recv_until(&e, &mut ws, "subscribed")["gap"], true);

    // An unknown stream closes with 4400 (state diffs and snapshots may still arrive first).
    e.send(&mut ws, json!({"t": "subscribe", "stream": "chat"}));
    let closed = loop {
        match e.recv(&mut ws) {
            Ok(v) if v["t"] == "diff" || v["t"] == "snapshot" => continue,
            other => break other,
        }
    };
    assert_eq!(closed, Err(Some(close::BAD_MESSAGE)));
}

// ---- Render jobs -------------------------------------------------------------------------------

mod render_jobs {
    use std::sync::atomic::Ordering;

    use super::*;
    use crate::core::as_run::copies;
    use crate::core::model::ServerStatus;
    use crate::core::render_jobs::tests::MockHost;
    use crate::core::render_jobs::{RenderHost, IN_FLIGHT_MAX};

    /// The mock capture set, the output server's port known, and the lower third taken once
    /// (its copy kept): a job body for it, out after `out_ms`.
    fn setup(e: &Env, out_ms: u64) -> (Arc<MockHost>, Value) {
        setup_with(e, out_ms, MockHost::new(out_ms as f64 + 300.0))
    }

    /// [`setup`] with a given mock capture.
    fn setup_with(e: &Env, out_ms: u64, host: Arc<MockHost>) -> (Arc<MockHost>, Value) {
        e.st.set_render_host(Some(host.clone() as Arc<dyn RenderHost>));
        let port: u16 = e.base.rsplit(':').next().unwrap().parse().unwrap();
        e.st.outputs_set_server(&ServerStatus::Running {
            port,
            url: format!("http://{}", e.base),
            lan_url: None,
            outdated_renderers: Vec::new(),
        });
        let tid = e.st.get_screen(&e.screen).unwrap().doc.meta.layers[0]
            .kind
            .template_id()
            .unwrap()
            .to_string();
        e.st.live().show(&e.screen, "l1").unwrap();
        let dir = e.st.project_dir().unwrap().join(copies::DIR).join(&tid);
        let rev = (0..500)
            .find_map(|_| {
                let r = std::fs::read_dir(&dir).ok().and_then(|d| {
                    d.flatten()
                        .find(|x| x.path().join("aired.json").is_file())
                        .map(|x| x.file_name().to_string_lossy().into_owned())
                });
                if r.is_none() {
                    std::thread::sleep(Duration::from_millis(10));
                }
                r
            })
            .expect("the copy");
        let body = json!({
            "client_job": "g1",
            "project": e.st.project_cloud_id().and_then(|(_, id)| id).unwrap(),
            "screen": e.screen,
            "layer": e.key(),
            "template": tid,
            "template_rev": rev,
            "rate": {"num": 25, "den": 1},
            "size": {"width": 256, "height": 144},
            "start_at_us": 1_792_000_000_000_000u64,
            "events": [
                {"t_us": 0, "kind": "in", "values": {"name": "Ingrid Vale"}},
                {"t_us": out_ms * 1000, "kind": "out"}
            ]
        });
        (host, body)
    }

    fn frames(e: &Env, job: &str) -> Ws {
        e.rt.block_on(async {
            let mut req = format!("ws://{}/api/render/{job}/frames", e.base)
                .into_client_request()
                .unwrap();
            req.headers_mut().insert(
                "Authorization",
                HeaderValue::from_str(&format!("Bearer {}", e.token)).unwrap(),
            );
            tokio_tungstenite::connect_async(req).await.unwrap().0
        })
    }

    /// The next frame message (a PNG's frame count 1, a hold's until) or text, within `wait`.
    enum Got {
        Png,
        Text(Value),
        Nothing,
        /// With the close code, if there was a close frame.
        Closed(Option<u16>),
    }

    fn next(e: &Env, ws: &mut Ws, wait: Duration) -> Got {
        e.rt.block_on(async {
            loop {
                match tokio::time::timeout(wait, ws.next()).await {
                    Err(_) => return Got::Nothing,
                    Ok(Some(Ok(WsMsg::Binary(_)))) => return Got::Png,
                    Ok(Some(Ok(WsMsg::Text(t)))) => {
                        return Got::Text(serde_json::from_str(&t).unwrap())
                    }
                    Ok(Some(Ok(WsMsg::Close(c)))) => {
                        return Got::Closed(c.map(|c| u16::from(c.code)))
                    }
                    Ok(None) | Ok(Some(Err(_))) => return Got::Closed(None),
                    Ok(Some(Ok(_))) => continue,
                }
            }
        })
    }

    fn state(e: &Env, job: &str) -> Value {
        e.req(reqwest::Method::GET, &format!("/api/render/{job}"), None)
            .1
    }

    fn wait_state(e: &Env, job: &str, want: &str) -> Value {
        for _ in 0..500 {
            let v = state(e, job);
            if v["state"] == want {
                return v;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        panic!("job never {want}: {}", state(e, job));
    }

    #[test]
    fn only_this_computer_may_render() {
        use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};
        assert!(render::is_local(IpAddr::V4(Ipv4Addr::LOCALHOST)));
        assert!(render::is_local(IpAddr::V6(Ipv6Addr::LOCALHOST)));
        assert!(render::is_local("::ffff:127.0.0.1".parse().unwrap()));
        assert!(!render::is_local("192.168.1.20".parse().unwrap()));
        assert!(!render::is_local("100.101.102.103".parse().unwrap()));
    }

    #[test]
    fn without_a_capture_the_routes_are_unsupported() {
        let e = env();
        let (status, v) = e.req(reqwest::Method::POST, "/api/render", Some(json!({})));
        assert_eq!((status, v["code"].as_str()), (501, Some("unsupported")));
        let (status, _) = e.req(reqwest::Method::GET, "/api/render", None);
        assert_eq!(status, 501);
    }

    #[test]
    fn a_job_waits_for_its_stream_then_back_pressure_holds_it_at_16_frames() {
        let e = env();
        let (host, body) = setup(&e, 10_000);
        let (status, v) = e.req(reqwest::Method::POST, "/api/render", Some(body));
        assert_eq!(status, 202, "{v}");
        let job = v["job"].as_str().unwrap().to_string();
        assert_eq!(v["state"], "queued");
        assert_eq!(v["client_job"], "g1");

        // Nothing renders before the stream opens.
        std::thread::sleep(Duration::from_millis(200));
        assert_eq!(host.opened.load(Ordering::SeqCst), 0);
        assert_eq!(state(&e, &job)["state"], "queued");

        let mut ws = frames(&e, &job);
        wait_state(&e, &job, "rendering");
        let mut got = 0;
        while got < IN_FLIGHT_MAX {
            match next(&e, &mut ws, Duration::from_secs(5)) {
                Got::Png => got += 1,
                Got::Text(v) if v["t"] == "hold" => got += 1,
                Got::Text(v) if v["t"] == "warning" => {}
                _ => panic!("expected {IN_FLIGHT_MAX} frames, got {got}"),
            }
        }
        // The first message is a PNG (checked by the order above: a hold can't come first since
        // every mock frame differs); then nothing until an ack.
        assert!(matches!(
            next(&e, &mut ws, Duration::from_millis(300)),
            Got::Nothing
        ));
        let drawn = host.drawn.load(Ordering::SeqCst);
        e.send(&mut ws, json!({"t": "ack", "frame": 0}));
        assert!(matches!(
            next(&e, &mut ws, Duration::from_secs(5)),
            Got::Png
        ));
        assert!(matches!(
            next(&e, &mut ws, Duration::from_millis(300)),
            Got::Nothing
        ));
        assert!(host.drawn.load(Ordering::SeqCst) <= drawn + 2);
        for _ in 0..500 {
            if state(&e, &job)["frames_done"] == 17 {
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        assert_eq!(state(&e, &job)["frames_done"], 17);

        // A second stream for the same job is refused.
        let refused = e.rt.block_on(async {
            let mut req = format!("ws://{}/api/render/{job}/frames", e.base)
                .into_client_request()
                .unwrap();
            req.headers_mut().insert(
                "Authorization",
                HeaderValue::from_str(&format!("Bearer {}", e.token)).unwrap(),
            );
            match tokio_tungstenite::connect_async(req).await {
                Err(tokio_tungstenite::tungstenite::Error::Http(r)) => r.status().as_u16(),
                other => panic!("{:?}", other.map(|_| ())),
            }
        });
        assert_eq!(refused, 503);

        // Closing the stream fails the job with `stream`.
        e.rt.block_on(ws.close(None)).ok();
        let v = wait_state(&e, &job, "failed");
        assert_eq!(v["error"]["code"], "stream");
    }

    #[test]
    fn an_acknowledged_job_runs_to_end_and_is_done() {
        let e = env();
        let (_, body) = setup(&e, 1_000);
        let v = e.req(reqwest::Method::POST, "/api/render", Some(body)).1;
        let job = v["job"].as_str().unwrap().to_string();
        let mut ws = frames(&e, &job);
        let mut frame = 0u64;
        let end = loop {
            match next(&e, &mut ws, Duration::from_secs(5)) {
                Got::Png => frame += 1,
                Got::Text(v) if v["t"] == "hold" => frame = v["until"].as_u64().unwrap(),
                Got::Text(v) if v["t"] == "end" => break v,
                Got::Text(v) if v["t"] == "warning" => continue,
                Got::Text(v) => panic!("{v}"),
                Got::Nothing | Got::Closed(_) => panic!("the stream stopped at frame {frame}"),
            }
            e.send(&mut ws, json!({"t": "ack", "frame": frame - 1}));
        };
        assert_eq!(end["frames"], 33);
        assert_eq!(end["alpha"], "straight");
        assert_eq!(end["size"], json!({"width": 256, "height": 144}));
        assert_eq!(frame, 33);
        let v = wait_state(&e, &job, "done");
        assert_eq!(v["frames"], 33);
        // The stream stays open after `end` until the client closes it.
        assert!(matches!(
            next(&e, &mut ws, Duration::from_millis(300)),
            Got::Nothing
        ));
        e.rt.block_on(ws.close(None)).ok();
        assert!(matches!(
            next(&e, &mut ws, Duration::from_secs(5)),
            Got::Closed(_)
        ));
        let list = e.req(reqwest::Method::GET, "/api/render", None).1;
        assert_eq!(list["jobs"][0]["job"], job.as_str());
    }

    /// A lower third out at 6 s on a page that is still until then: frame 0, a hold up to 150,
    /// 8 frames of the out, `end` at 158. Ten messages: the job ends without any ack.
    fn held(e: &Env) -> (Arc<MockHost>, Value) {
        setup_with(e, 6_000, MockHost::with(6_300.0, 6_000.0, f64::INFINITY))
    }

    fn post_job(e: &Env, body: &Value) -> String {
        let (status, v) = e.req(reqwest::Method::POST, "/api/render", Some(body.clone()));
        assert_eq!(status, 202, "{v}");
        v["job"].as_str().unwrap().to_string()
    }

    /// Reads up to and including the last message (`end` or `error`): (PNGs, holds, last).
    fn read_to_last(e: &Env, ws: &mut Ws) -> (usize, Vec<u64>, Value) {
        let (mut pngs, mut holds) = (0, Vec::new());
        loop {
            match next(e, ws, Duration::from_secs(5)) {
                Got::Png => pngs += 1,
                Got::Text(v) if v["t"] == "hold" => holds.push(v["until"].as_u64().unwrap()),
                Got::Text(v) if v["t"] == "warning" => {}
                Got::Text(v) => return (pngs, holds, v),
                Got::Nothing => panic!("nothing after {pngs} PNGs"),
                Got::Closed(c) => panic!("closed ({c:?}) after {pngs} PNGs"),
            }
        }
    }

    #[test]
    fn a_client_that_acks_seconds_after_the_job_ended_still_reads_end() {
        let e = env();
        let (_, body) = held(&e);
        let job = post_job(&e, &body);
        let mut ws = frames(&e, &job);
        // Kinetra is done (everything sent) while the client is still busy with the hold.
        wait_state(&e, &job, "done");
        std::thread::sleep(Duration::from_secs(3));
        e.send(&mut ws, json!({"t": "ack", "frame": 0}));
        e.send(&mut ws, json!({"t": "ack", "frame": 75}));
        std::thread::sleep(Duration::from_millis(300));
        let (pngs, holds, last) = read_to_last(&e, &mut ws);
        assert_eq!((pngs, holds), (9, vec![150]));
        assert_eq!(last["t"], "end", "{last}");
        assert_eq!(last["frames"], 158);
        // More acks after `end` are fine; the stream stays open until the client closes it.
        e.send(&mut ws, json!({"t": "ack", "frame": 157}));
        assert!(matches!(
            next(&e, &mut ws, Duration::from_millis(500)),
            Got::Nothing
        ));
        e.rt.block_on(ws.close(None)).ok();
        assert!(matches!(
            next(&e, &mut ws, Duration::from_secs(5)),
            Got::Closed(_)
        ));
    }

    #[test]
    fn a_client_that_acks_seconds_after_the_job_failed_still_reads_error() {
        let e = env();
        // The page fails at frame 150, after the hold.
        let (_, body) = setup_with(&e, 6_000, MockHost::with(6_300.0, 6_000.0, 6_000.0));
        let job = post_job(&e, &body);
        let mut ws = frames(&e, &job);
        let v = wait_state(&e, &job, "failed");
        assert_eq!(v["error"]["code"], "failed");
        std::thread::sleep(Duration::from_secs(3));
        e.send(&mut ws, json!({"t": "ack", "frame": 0}));
        std::thread::sleep(Duration::from_millis(300));
        let (pngs, _, last) = read_to_last(&e, &mut ws);
        assert_eq!(pngs, 1);
        assert_eq!(last["t"], "error", "{last}");
        assert_eq!(last["code"], "failed");
        assert!(matches!(
            next(&e, &mut ws, Duration::from_millis(500)),
            Got::Nothing
        ));
        e.rt.block_on(ws.close(None)).ok();
        assert!(matches!(
            next(&e, &mut ws, Duration::from_secs(5)),
            Got::Closed(_)
        ));
    }

    #[test]
    fn silent_or_vanished_clients_hold_up_neither_the_next_job_nor_shutdown() {
        let e = env();
        let (_, body) = held(&e);
        // A: ends, then its client goes silent (reads nothing, closes nothing).
        let a = post_job(&e, &body);
        let mut silent = frames(&e, &a);
        wait_state(&e, &a, "done");
        // B: ends, then its client vanishes without a close.
        let b = post_job(&e, &body);
        let vanished = frames(&e, &b);
        wait_state(&e, &b, "done");
        drop(vanished);
        // C renders at once: neither A nor B holds the slot.
        let c = post_job(&e, &body);
        let mut ws = frames(&e, &c);
        let (_, _, last) = read_to_last(&e, &mut ws);
        assert_eq!(last["t"], "end");
        wait_state(&e, &c, "done");

        // Stopping the server closes the silent stream at once (going away).
        if let Some(stop) = e.stop.lock().unwrap().take() {
            let _ = stop.send(());
        }
        let started = std::time::Instant::now();
        let closed = loop {
            match next(&e, &mut silent, Duration::from_secs(5)) {
                Got::Png | Got::Text(_) => continue,
                other => break other,
            }
        };
        assert!(
            matches!(closed, Got::Closed(Some(1001))),
            "the silent stream wasn't closed as going away"
        );
        assert!(started.elapsed() < Duration::from_secs(3));
    }

    #[test]
    fn after_the_last_message_the_stream_closes_once_the_client_is_quiet_for_the_limit() {
        let e = env();
        e.st.set_render_linger(Duration::from_millis(700));
        let (_, body) = held(&e);
        let job = post_job(&e, &body);
        let mut ws = frames(&e, &job);
        let (_, _, last) = read_to_last(&e, &mut ws);
        assert_eq!(last["t"], "end");

        // Each text or binary message starts the limit again: open for 2 s of acks.
        let busy = std::time::Instant::now();
        while busy.elapsed() < Duration::from_secs(2) {
            e.send(&mut ws, json!({"t": "ack", "frame": 157}));
            assert!(
                matches!(next(&e, &mut ws, Duration::from_millis(300)), Got::Nothing),
                "closed while the client was acking"
            );
        }
        // A binary message counts too; after it, pongs don't: it closes one limit later.
        e.rt.block_on(ws.send(WsMsg::Binary(vec![1u8].into())))
            .unwrap();
        let quiet = std::time::Instant::now();
        let closed = loop {
            assert!(quiet.elapsed() < Duration::from_secs(5), "never closed");
            e.rt.block_on(ws.send(WsMsg::Pong(Vec::new().into())))
                .unwrap();
            match next(&e, &mut ws, Duration::from_millis(150)) {
                Got::Nothing => continue,
                other => break other,
            }
        };
        assert!(matches!(closed, Got::Closed(Some(1000))));
        let after = quiet.elapsed();
        assert!(
            after >= Duration::from_millis(500),
            "closed after {after:?}"
        );
        assert!(
            after < Duration::from_millis(1500),
            "closed after {after:?}"
        );
    }

    #[test]
    fn the_quiet_limit_never_applies_before_the_last_message() {
        let e = env();
        e.st.set_render_linger(Duration::from_millis(300));
        let (_, body) = setup(&e, 10_000);
        let job = post_job(&e, &body);
        let mut ws = frames(&e, &job);
        for _ in 0..IN_FLIGHT_MAX {
            assert!(matches!(
                next(&e, &mut ws, Duration::from_secs(5)),
                Got::Png
            ));
        }
        // Waiting for acks with the window full: no limit, however quiet the client is.
        assert!(matches!(
            next(&e, &mut ws, Duration::from_millis(1500)),
            Got::Nothing
        ));
        assert_eq!(state(&e, &job)["state"], "rendering");
        e.send(&mut ws, json!({"t": "ack", "frame": 0}));
        assert!(matches!(
            next(&e, &mut ws, Duration::from_secs(5)),
            Got::Png
        ));
    }

    #[test]
    fn cancelling_a_rendering_job_ends_its_stream() {
        let e = env();
        let (_, body) = setup(&e, 10_000);
        let job = e.req(reqwest::Method::POST, "/api/render", Some(body)).1["job"]
            .as_str()
            .unwrap()
            .to_string();
        let mut ws = frames(&e, &job);
        wait_state(&e, &job, "rendering");
        let (status, v) = e.req(reqwest::Method::DELETE, &format!("/api/render/{job}"), None);
        assert_eq!(status, 200, "{v}");
        let closed = loop {
            match next(&e, &mut ws, Duration::from_secs(5)) {
                Got::Png | Got::Text(_) => continue,
                other => break other,
            }
        };
        assert!(matches!(closed, Got::Closed(Some(1000))));
        wait_state(&e, &job, "cancelled");
        let (status, _) = e.req(reqwest::Method::GET, "/api/render/r_nothing", None);
        assert_eq!(status, 404);
    }
}
