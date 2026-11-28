//! How a controller reaches the driver, and how its tool calls are run.
//!
//! Two links carry the same messages ({type:"call"} in, {type:"result"} out):
//! - local: a WebSocket on 127.0.0.1, for an AI running on this computer. No relay, no code, no round trip
//!   over the internet. The port and a random token are written to %LOCALAPPDATA%\Asctrl\local.json, which
//!   only this user can read; a connection must present the token (and must not come from a web page).
//! - relay: both sides connect out to a relay and are paired by the 6-digit code on screen, so the
//!   computer can be anywhere, behind any router.

use crate::{AgentState, RelayState, Via, admin, attach, detach, fx, overlay, publish, random_code, tools};
use futures_util::{SinkExt, StreamExt};
use serde_json::{Value, json};
use std::time::Duration;
use tauri::{AppHandle, Manager};
use tokio::sync::{mpsc, oneshot};
use tokio_tungstenite::tungstenite::Message as WsMsg;
use tokio_tungstenite::tungstenite::protocol::WebSocketConfig;

/// The protocol this driver speaks (src/shared/protocol.ts PROTOCOL)
pub const PROTOCOL: u32 = 2;

/// The agent can sit idle for a long time while the person reads the code out. Without traffic a home
/// router forgets the connection and the code silently stops working, so ping the relay regularly;
/// a ping that can't be delivered also makes a dead connection surface as an error.
const PING_EVERY: Duration = Duration::from_secs(25);

/// Uploads travel as one message: 20 MB of file is 27 MB of base64
fn ws_config() -> WebSocketConfig {
    WebSocketConfig::default().max_message_size(Some(64 << 20)).max_frame_size(Some(64 << 20))
}

/// Remote access is opt-in on the machine being controlled.
pub fn relay_url() -> Option<String> {
    if let Some(u) = crate::arg("--relay").or_else(|| std::env::var("ASCTRL_RELAY_URL").ok()) {
        return Some(u.trim().to_owned()).filter(|s| !s.is_empty());
    }
    std::env::current_exe()
        .ok()
        .and_then(|p| std::fs::read_to_string(p.with_file_name("relay.txt")).ok())
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
}

fn checked_relay_url(raw: String) -> Result<String, String> {
    let url = tauri::Url::parse(&raw).map_err(|_| "Invalid relay URL")?;
    if url.host_str().is_none() || !url.username().is_empty() || url.password().is_some() || url.fragment().is_some() {
        return Err("Use a relay URL with a hostname and no embedded credentials or fragment".into());
    }
    let loopback = url.host_str().is_some_and(|h| h == "localhost" || h.trim_matches(['[', ']']).parse::<std::net::IpAddr>().is_ok_and(|ip| ip.is_loopback()));
    if url.scheme() == "wss" || (url.scheme() == "ws" && loopback) {
        Ok(raw)
    } else {
        Err("Remote relays require wss:// with a trusted certificate".into())
    }
}

/// An explicitly configured private relay can use its own CA without changing system-wide trust.
fn relay_tls() -> Result<Option<tokio_tungstenite::Connector>, String> {
    use rustls::pki_types::{CertificateDer, pem::PemObject};
    let Some(path) = std::env::var_os("ASCTRL_RELAY_CA_FILE").filter(|p| !p.is_empty()) else { return Ok(None) };
    let certificates = CertificateDer::pem_file_iter(path).map_err(|e| format!("Cannot open relay CA file: {e}"))?;
    let mut roots = rustls::RootCertStore::empty();
    for certificate in certificates {
        roots.add(certificate.map_err(|e| format!("Invalid relay CA certificate: {e}"))?).map_err(|e| format!("Invalid relay CA certificate: {e}"))?;
    }
    if roots.is_empty() {
        return Err("Relay CA file contains no PEM certificates".into());
    }
    let config = rustls::ClientConfig::builder().with_root_certificates(roots).with_no_client_auth();
    Ok(Some(tokio_tungstenite::Connector::Rustls(config.into())))
}

// ---- Running a call ----

/// Arguments sent to the UI: large data removed, long text truncated
fn fx_args(args: &Value) -> Value {
    let mut a = args.clone();
    if let Some(o) = a.as_object_mut() {
        o.remove("data");
        for v in o.values_mut() {
            if let Some(t) = v.as_str()
                && t.chars().count() > 4000
            {
                *v = json!(t.chars().take(4000).collect::<String>());
            }
        }
    }
    a
}

/// Tools that may move the mouse: pause overlay interaction while they run so they don't hit the orb
fn moves_mouse(tool: &str) -> bool {
    matches!(tool, "click" | "exec" | "resume" | "scroll" | "drag" | "mouse" | "type_text" | "set_value")
}

pub fn reply(tx: &mpsc::UnboundedSender<String>, id: &str, out: tools::Output) {
    let mut v = serde_json::to_value(out).unwrap_or(json!({ "ok": false }));
    v["type"] = json!("result");
    v["id"] = json!(id);
    let _ = tx.send(v.to_string());
}

pub fn reply_text(tx: &mpsc::UnboundedSender<String>, id: &str, ok: bool, msg: &str) {
    let out = if ok {
        tools::Output { ok, text: Some(msg.into()), ..Default::default() }
    } else {
        tools::Output { ok, error: Some(msg.into()), ..Default::default() }
    };
    reply(tx, id, out);
}

/// Run one tool call from a controller; the result goes back on `tx`
fn dispatch(app: &AppHandle, tx: &mpsc::UnboundedSender<String>, msg: &Value) {
    let s = |k: &str| msg.get(k).and_then(Value::as_str).unwrap_or("").to_string();
    let (id, tool) = (s("id"), s("tool"));
    if tools::tool_disabled(&tool) {
        return reply_text(tx, &id, false, &format!("Tool disabled on this driver: {tool}"));
    }
    let args = msg.get("args").cloned().unwrap_or(json!({}));
    let (app, tx) = (app.clone(), tx.clone());
    let Ok(call) = app.state::<AgentState>().ctx.calls.clone().try_read_owned() else {
        reply_text(&tx, &id, false, "The controller session is ending");
        return;
    };
    tauri::async_runtime::spawn(tools::in_session(async move {
        let _call = call;
        if tools::session_over() {
            return;
        }
        let st = app.state::<AgentState>();
        match tool.as_str() {
            "request_admin" => admin::request_admin(app.clone(), tx, id).await,
            "restart_computer" => admin::restart_computer(app.clone(), tx, id, args).await,
            _ => {
                let ov = app.state::<overlay::Overlay>();
                // The orb can't catch the pointer for the whole call, however long it runs, and 1.2 s after
                let driving = moves_mouse(&tool).then(|| ov.driving(Duration::from_millis(1200)));
                // A plan's own look round (to find candidates) is not work to show
                if args.get("silent").and_then(Value::as_bool).unwrap_or(false) {
                    let out = fx::CALL_ID.scope(id.clone(), tools::run(&st.ctx, &tool, &args)).await;
                    drop(driving);
                    reply(&tx, &id, out);
                    return;
                }
                let before = tools::fx_before(&st.ctx, &tool, &args);
                crate::fx::emit(json!({ "phase": "start", "id": id, "tool": tool, "args": fx_args(&args), "geo": before }));
                let out = fx::CALL_ID.scope(id.clone(), tools::run(&st.ctx, &tool, &args)).await;
                drop(driving);
                let after = tools::fx_after(&st.ctx, &tool, &before, &out);
                let shown: String = out.body().chars().take(6000).collect();
                let quiet = tools::probe_missed(&args, &out);
                crate::fx::emit(json!({ "phase": "end", "id": id, "tool": tool, "ok": out.ok, "quiet": quiet, "text": shown, "geo": after }));
                reply(&tx, &id, out);
            }
        }
    }));
}

// ---- Relay ----

pub async fn relay_loop(app: AppHandle) {
    let Some(raw) = relay_url() else {
        set_relay(&app, RelayState::LocalOnly);
        return;
    };
    let url = match checked_relay_url(raw) {
        Ok(url) => url,
        Err(e) => return set_relay(&app, RelayState::Offline(e)),
    };
    let tls = match relay_tls() {
        Ok(tls) => tls,
        Err(e) => return set_relay(&app, RelayState::Offline(e)),
    };
    loop {
        set_relay(&app, RelayState::Connecting);
        if let Err(e) = relay_once(&app, &url, tls.clone()).await {
            set_relay(&app, RelayState::Offline(e));
        }
        detach(&app, Via::Relay).await;
        tokio::time::sleep(Duration::from_secs(3)).await;
    }
}

/// How long a code shown on screen stays good while nobody is connected (`ASCTRL_CODE_TTL_MIN`, minutes; 0: for
/// as long as the driver runs). A code read aloud or left on a screen can't be used later by whoever saw it.
fn code_ttl() -> Option<Duration> {
    let min = std::env::var("ASCTRL_CODE_TTL_MIN").ok().and_then(|v| v.trim().parse::<f64>().ok()).unwrap_or(10.0);
    (min > 0.0).then(|| Duration::from_secs_f64(min * 60.0))
}

/// Give the relay a new code once the one on screen has waited `code_ttl` with nobody connected. A session
/// holds its code; the wait starts again when the session ends or the code changes for another reason.
pub async fn expire_codes(app: AppHandle) {
    let Some(ttl) = code_ttl() else { return };
    let st = app.state::<AgentState>();
    let mut seen = String::new();
    let mut since = std::time::Instant::now();
    loop {
        tokio::time::sleep(Duration::from_secs(15).min(ttl)).await;
        let code = st.code.lock().unwrap().clone();
        let waiting = matches!(*st.relay.lock().unwrap(), RelayState::Ready) && st.controller.lock().unwrap().is_none();
        if code != seen || !waiting {
            seen = code;
            since = std::time::Instant::now();
            continue;
        }
        if since.elapsed() >= ttl {
            *st.code.lock().unwrap() = random_code();
            st.fixed_code.store(false, std::sync::atomic::Ordering::SeqCst);
            crate::note_exit(&format!("code renewed: nobody connected for {} min", ttl.as_secs() / 60));
            // The relay link starts over and registers the new code
            st.kick_relay.notify_one();
        }
    }
}

fn set_relay(app: &AppHandle, s: RelayState) {
    *app.state::<AgentState>().relay.lock().unwrap() = s;
    publish(app);
}

async fn relay_once(app: &AppHandle, url: &str, tls: Option<tokio_tungstenite::Connector>) -> Result<(), String> {
    let st = app.state::<AgentState>();
    let (ws, _) = tokio_tungstenite::connect_async_tls_with_config(url, Some(ws_config()), true, tls).await.map_err(|e| e.to_string())?;
    let (mut sink, mut stream) = ws.split();

    // Every outgoing message goes through this channel so reads and writes never block each other.
    // The writer stops on `stop`, not when the last sender is dropped: tool calls still running hold
    // senders for as long as they run (up to 10 minutes), and "End session" must close the connection now.
    let (tx, mut rx) = mpsc::unbounded_channel::<String>();
    let (stop, mut stopped) = oneshot::channel::<()>();
    let writer = tokio::spawn(async move {
        let mut ping = tokio::time::interval_at(tokio::time::Instant::now() + PING_EVERY, PING_EVERY);
        loop {
            // Biased: results already queued are sent before the stop is honoured
            let sent = tokio::select! {
                biased;
                msg = rx.recv() => match msg {
                    Some(s) => sink.send(WsMsg::text(s)).await,
                    None => break,
                },
                _ = &mut stopped => break,
                _ = ping.tick() => sink.send(WsMsg::Ping(Default::default())).await,
            };
            if sent.is_err() {
                break;
            }
        }
        let _ = sink.close().await;
    });

    let code = st.code.lock().unwrap().clone();
    let hostname = std::env::var("COMPUTERNAME").unwrap_or_else(|_| "unknown".into());
    let _ = tx.send(json!({ "type": "agent_hello", "code": code, "hostname": hostname, "protocol": PROTOCOL }).to_string());
    set_relay(app, RelayState::Ready);

    // A controller coming or going waits for the one before to be cleaned up, which can take seconds: that is
    // done in order on a task of its own, so this link keeps reading meanwhile (pings answered, End session
    // heard). Calls need no such order: a controller sends them only once it was told it is paired.
    let (lifecycle, mut changes) = mpsc::unbounded_channel::<Value>();
    {
        let (app, tx) = (app.clone(), tx.clone());
        tokio::spawn(async move {
            while let Some(m) = changes.recv().await {
                let _ = relay_message(&app, &tx, m).await;
            }
        });
    }

    let result = loop {
        tokio::select! {
            _ = st.kick_relay.notified() => break Ok(()),
            msg = stream.next() => match msg {
                None => break Err("Lost the connection to the server".into()),
                Some(Err(e)) => break Err(e.to_string()),
                Some(Ok(WsMsg::Text(t))) => {
                    let Ok(v) = serde_json::from_str::<Value>(t.as_str()) else { continue };
                    if matches!(v.get("type").and_then(Value::as_str), Some("consent_request" | "peer_left")) {
                        let _ = lifecycle.send(v);
                    } else if let Err(e) = relay_message(app, &tx, v).await {
                        break Err(e);
                    }
                }
                Some(Ok(_)) => {}
            }
        }
    };
    drop(lifecycle);

    let _ = stop.send(());
    let _ = writer.await;
    result
}

async fn relay_message(app: &AppHandle, tx: &mpsc::UnboundedSender<String>, msg: Value) -> Result<(), String> {
    let st = app.state::<AgentState>();
    let s = |k: &str| msg.get(k).and_then(Value::as_str).unwrap_or("").to_string();
    match msg.get("type").and_then(Value::as_str) {
        Some("consent_request") => {
            // Having the code is enough to connect: the person handed it out on purpose, and the session
            // is shown on their screen the whole time. Refused while someone else is driving (an AI on this machine).
            let allow = attach(app, &s("techName"), Via::Relay).await.is_ok();
            let _ = tx.send(json!({ "type": "consent_reply", "allow": allow }).to_string());
        }
        // Only the controller that is attached through the relay may call
        Some("call") if st.controller.lock().unwrap().as_ref().is_some_and(|c| c.via == Via::Relay) => dispatch(app, tx, &msg),
        Some("peer_left") => detach(app, Via::Relay).await,
        Some("error") => {
            // Most likely a code collision: pick a new random code; with a fixed code (just restarted elevated), wait for the old process to exit and retry
            if !st.fixed_code.load(std::sync::atomic::Ordering::SeqCst) {
                *st.code.lock().unwrap() = random_code();
            }
            return Err(s("message"));
        }
        _ => {}
    }
    Ok(())
}

// ---- Local ----

/// Where the address file goes. ASCTRL_LOCAL_FILE moves it, so a second driver (a test run) never
/// overwrites the one the user's own driver wrote.
fn local_file() -> Option<std::path::PathBuf> {
    if let Some(p) = std::env::var_os("ASCTRL_LOCAL_FILE").filter(|p| !p.is_empty()) {
        return Some(p.into());
    }
    Some(std::path::PathBuf::from(std::env::var_os("LOCALAPPDATA")?).join("Asctrl").join("local.json"))
}

/// Remove the address file on exit, unless a newer instance (the elevated one) has already written its own
pub fn forget_local() {
    let Some(path) = local_file() else { return };
    let ours = std::fs::read_to_string(&path).ok().and_then(|s| serde_json::from_str::<Value>(&s).ok()).and_then(|v| v.get("pid").and_then(Value::as_u64)) == Some(std::process::id() as u64);
    if ours {
        let _ = std::fs::remove_file(path);
    }
}

/// Listen on the loopback interface for a controller on this machine
pub async fn local_server(app: AppHandle) {
    let listener = match tokio::net::TcpListener::bind(("127.0.0.1", 0)).await {
        Ok(l) => l,
        Err(e) => return eprintln!("local link unavailable: {e}"),
    };
    let Ok(port) = listener.local_addr().map(|a| a.port()) else { return };
    let token: String = (0..32).map(|_| format!("{:x}", rand::random_range(0..16u8))).collect();
    if let Some(path) = local_file() {
        if let Some(dir) = path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let info = json!({
            "port": port,
            "token": token,
            "pid": std::process::id(),
            "exe": std::env::current_exe().ok().map(|p| p.to_string_lossy().into_owned()),
            "version": env!("CARGO_PKG_VERSION"),
            "admin": crate::is_elevated(),
        });
        if let Err(e) = std::fs::write(&path, info.to_string()) {
            eprintln!("could not write {}: {e}", path.display());
        }
    }
    loop {
        let Ok((stream, _)) = listener.accept().await else {
            tokio::time::sleep(Duration::from_millis(200)).await;
            continue;
        };
        tokio::spawn(local_session(app.clone(), stream, token.clone()));
    }
}

// The handshake callback's error type is the WebSocket library's own
#[allow(clippy::result_large_err)]
async fn local_session(app: AppHandle, stream: tokio::net::TcpStream, token: String) {
    use tokio_tungstenite::tungstenite::handshake::server::{ErrorResponse, Request, Response};
    let _ = stream.set_nodelay(true);
    // A web page can open a WebSocket to localhost, and a browser always says where from: refuse those
    let no_browsers = |req: &Request, resp: Response| -> Result<Response, ErrorResponse> {
        if req.headers().contains_key("origin") {
            let mut r = ErrorResponse::new(Some("not for web pages".into()));
            *r.status_mut() = tokio_tungstenite::tungstenite::http::StatusCode::FORBIDDEN;
            return Err(r);
        }
        Ok(resp)
    };
    let Ok(ws) = tokio_tungstenite::accept_hdr_async_with_config(stream, no_browsers, Some(ws_config())).await else { return };
    let (mut sink, mut stream) = ws.split();

    // The first message must be the hello with the token, promptly
    let hello = match tokio::time::timeout(Duration::from_secs(5), stream.next()).await {
        Ok(Some(Ok(WsMsg::Text(t)))) => serde_json::from_str::<Value>(t.as_str()).unwrap_or(Value::Null),
        _ => return,
    };
    let given = hello.get("token").and_then(Value::as_str).unwrap_or("");
    let refuse = if hello.get("type").and_then(Value::as_str) != Some("local_hello") || given.len() != token.len() || !given.bytes().zip(token.bytes()).fold(true, |ok, (a, b)| ok & (a == b)) {
        Some("Wrong token".to_string())
    } else {
        let name = hello.get("name").and_then(Value::as_str).unwrap_or("").trim().chars().take(64).collect::<String>();
        attach(&app, if name.is_empty() { "Local AI" } else { &name }, Via::Local).await.err()
    };
    if let Some(message) = refuse {
        let _ = sink.send(WsMsg::text(json!({ "type": "error", "message": message }).to_string())).await;
        let _ = sink.close().await;
        return;
    }
    let hostname = std::env::var("COMPUTERNAME").unwrap_or_else(|_| "this computer".into());
    let paired = json!({ "type": "paired", "hostname": hostname, "local": true, "admin": crate::is_elevated(), "protocol": PROTOCOL }).to_string();

    let (tx, mut rx) = mpsc::unbounded_channel::<String>();
    let (stop, mut stopped) = oneshot::channel::<()>();
    let _ = tx.send(paired);
    let writer = tokio::spawn(async move {
        loop {
            let sent = tokio::select! {
                biased;
                msg = rx.recv() => match msg {
                    Some(s) => sink.send(WsMsg::text(s)).await,
                    None => break,
                },
                _ = &mut stopped => break,
            };
            if sent.is_err() {
                break;
            }
        }
        let _ = sink.close().await;
    });

    let st = app.state::<AgentState>();
    loop {
        tokio::select! {
            _ = st.kick_local.notified() => break,
            msg = stream.next() => match msg {
                Some(Ok(WsMsg::Text(t))) => {
                    if let Ok(v) = serde_json::from_str::<Value>(t.as_str())
                        && v.get("type").and_then(Value::as_str) == Some("call") {
                            dispatch(&app, &tx, &v);
                        }
                }
                Some(Ok(WsMsg::Close(_))) | Some(Err(_)) | None => break,
                Some(Ok(_)) => {}
            }
        }
    }
    let _ = stop.send(());
    let _ = writer.await;
    detach(&app, Via::Local).await;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn remote_relays_require_tls() {
        for url in ["wss://relay.example/relay", "ws://127.0.0.1:8787", "ws://[::1]:8787", "ws://localhost:8787"] {
            assert!(checked_relay_url(url.into()).is_ok());
        }
        for url in ["ws://relay.example", "ws://192.0.2.1", "https://relay.example", "not an address"] {
            assert!(checked_relay_url(url.into()).is_err());
        }
    }
}
