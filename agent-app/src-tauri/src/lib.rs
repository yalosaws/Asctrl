//! Asctrl driver: the program on the computer being used. It gives an AI eyes and hands there (see `tools`),
//! reachable two ways (see `link`): directly on this machine, or from anywhere through a relay with a
//! 6-digit code. Whatever the AI does is shown on screen by the overlay.
//! The wire protocol matches ../../src/shared/protocol.ts.

mod events;
mod admin;
mod capture;
mod browser_ext;
mod cdp;
mod files;
mod fx;
mod input;
mod jobs;
mod link;
mod ocr;
mod overlay;
mod presence;
mod safety;
mod screen;
mod shell;
mod tools;
mod uia;
mod until;
mod winmgr;
mod wgc;

use serde_json::{Value, json};
use std::sync::Mutex;
use tauri::{AppHandle, Emitter, Manager, State};
use tokio::sync::Notify;

/// How a controller reached us
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Via {
    /// Through the relay, with the code
    Relay,
    /// Straight from this machine
    Local,
}

struct Controller {
    name: String,
    via: Via,
}

#[derive(Default)]
enum RelayState {
    #[default]
    Connecting,
    LocalOnly,
    Ready,
    Offline(String),
}

#[derive(Default)]
struct AgentState {
    code: Mutex<String>,
    /// The code was given on the command line (e.g. after an elevated restart); on a collision, retry instead of picking a new one
    fixed_code: std::sync::atomic::AtomicBool,
    /// Who is driving. One at a time: there is one mouse and one keyboard.
    controller: Mutex<Option<Controller>>,
    handoff: tokio::sync::Mutex<()>,
    relay: Mutex<RelayState>,
    /// The user clicked "End session": each link drops its controller
    kick_relay: Notify,
    kick_local: Notify,
    /// Latest status, replayed to the UI when it first loads
    status: Mutex<Value>,
    ctx: std::sync::Arc<tools::Ctx>,
    /// The question on the overlay (an action that can't be undone or sends something out), if one is up
    question: Mutex<Option<Value>>,
    /// Where the person's answer to it goes; dropped (a no) when the session ends first
    answer: Mutex<Option<tokio::sync::oneshot::Sender<bool>>>,
    /// One question at a time: actions asked about together wait their turn
    asking: tokio::sync::Mutex<()>,
}

/// How long a question waits for the person; no answer is a no
const CONSENT_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(120);

fn arg(name: &str) -> Option<String> {
    let args: Vec<String> = std::env::args().collect();
    args.iter().position(|a| a == name).and_then(|i| args.get(i + 1).cloned())
}

fn random_code() -> String {
    format!("{:06}", rand::random_range(0..1_000_000))
}

fn is_elevated() -> bool {
    unsafe { windows::Win32::UI::Shell::IsUserAnAdmin().as_bool() }
}

/// One line in %LOCALAPPDATA%\Asctrl\driver.log: when the driver started, and why it stopped. The driver used to
/// disappear with nothing to say why; every way out now writes its reason here first.
pub fn note_exit(reason: &str) {
    use std::io::Write;
    let Some(base) = std::env::var_os("LOCALAPPDATA") else { return };
    let dir = std::path::PathBuf::from(base).join("Asctrl");
    let _ = std::fs::create_dir_all(&dir);
    let file = dir.join("driver.log");
    // Kept small: the older half moves aside
    if std::fs::metadata(&file).map(|m| m.len() > 1 << 20).unwrap_or(false) {
        let _ = std::fs::rename(&file, file.with_extension("log.1"));
    }
    let secs = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(&file) {
        let _ = writeln!(f, "{secs} pid {} {reason}", std::process::id());
    }
}

/// What the UI should show right now: who is connected, else how the relay is doing
fn current_status(st: &AgentState) -> Value {
    let code = st.code.lock().unwrap().clone();
    let mut status = if let Some(c) = &*st.controller.lock().unwrap() {
        json!({ "state": "connected", "techName": c.name, "code": code })
    } else {
        match &*st.relay.lock().unwrap() {
            RelayState::LocalOnly => json!({ "state": "local" }),
            RelayState::Ready => json!({ "state": "ready", "code": code }),
            RelayState::Connecting => json!({ "state": "connecting" }),
            RelayState::Offline(m) => json!({ "state": "offline", "message": m }),
        }
    };
    // Whether risky actions wait for a yes, for the switch in the orb's menu
    status["asking"] = json!(safety::asking());
    status
}

/// Work out the status again and tell the UI
fn publish(app: &AppHandle) {
    let st = app.state::<AgentState>();
    let status = current_status(&st);
    *st.status.lock().unwrap() = status.clone();
    let _ = app.emit("status", status);
}

/// The overlay is always on top; this just makes sure it is visible
fn bring_to_front(app: &AppHandle) {
    if let Some(w) = app.get_webview_window("main") {
        overlay::show(&w);
        let _ = w.set_always_on_top(true);
    }
}

/// A controller asks to take over. Refused while another one is driving.
async fn attach(app: &AppHandle, name: &str, via: Via) -> Result<(), String> {
    let st = app.state::<AgentState>();
    let _handoff = st.handoff.lock().await;
    {
        let mut c = st.controller.lock().unwrap();
        if let Some(cur) = &*c {
            return Err(format!("{} is already controlling this computer", if cur.name.is_empty() { "Someone" } else { &cur.name }));
        }
        *c = Some(Controller { name: name.to_string(), via });
    }
    publish(app);
    bring_to_front(app);
    Ok(())
}

/// The controller that came in over `via` has left (or its link dropped): end what it started
async fn detach(app: &AppHandle, via: Via) {
    let st = app.state::<AgentState>();
    let _handoff = st.handoff.lock().await;
    {
        let mut c = st.controller.lock().unwrap();
        if c.as_ref().is_none_or(|c| c.via != via) {
            return;
        }
        *c = None;
    }
    // Nothing it pressed stays held down: a button left down turns the person's mouse into a drag
    crate::input::release_all();
    // A question from the controller that just left can no longer be answered: it counts as a no
    st.answer.lock().unwrap().take();
    if st.question.lock().unwrap().take().is_some() {
        let _ = app.emit("ask", Value::Null);
    }
    publish(app);
    st.ctx.reset().await;
}

/// Ask the person at the computer whether the AI may do `what` (`level`: irreversible or external), on the
/// overlay. No answer within CONSENT_TIMEOUT, or the session ending first, is a no.
pub async fn confirm_act(what: &str, level: &str) -> bool {
    let Some(app) = APP.get() else { return false };
    let st = app.state::<AgentState>();
    let _turn = st.asking.lock().await;
    if st.controller.lock().unwrap().is_none() {
        return false;
    }
    let (tx, rx) = tokio::sync::oneshot::channel::<bool>();
    let q = json!({ "techName": controller_name(), "what": what, "level": level, "timeoutSec": CONSENT_TIMEOUT.as_secs() });
    *st.answer.lock().unwrap() = Some(tx);
    *st.question.lock().unwrap() = Some(q.clone());
    bring_to_front(app);
    let _ = app.emit("ask", q);
    let allow = matches!(tokio::time::timeout(CONSENT_TIMEOUT, rx).await, Ok(Ok(true)));
    st.answer.lock().unwrap().take();
    if st.question.lock().unwrap().take().is_some() {
        let _ = app.emit("ask", Value::Null);
    }
    allow
}

/// The app, for the action log
static APP: std::sync::OnceLock<AppHandle> = std::sync::OnceLock::new();

/// Who is driving, for the action log
pub fn controller_name() -> String {
    APP.get().and_then(|a| a.state::<AgentState>().controller.lock().unwrap().as_ref().map(|c| c.name.clone())).unwrap_or_default()
}

// ---- Commands called by the UI ----

#[tauri::command]
fn get_status(st: State<AgentState>) -> Value {
    st.status.lock().unwrap().clone()
}

/// The question on the overlay, for a UI that loads while one is up
#[tauri::command]
fn get_question(st: State<AgentState>) -> Value {
    st.question.lock().unwrap().clone().unwrap_or(Value::Null)
}

/// The person answered the question on the overlay
#[tauri::command]
fn respond(st: State<AgentState>, allow: bool) {
    if let Some(tx) = st.answer.lock().unwrap().take() {
        let _ = tx.send(allow);
    }
}

/// The person turned asking before risky actions on or off in the orb's menu. Off only while no AI is
/// connected: an AI operating this computer could otherwise press the switch itself.
#[tauri::command]
fn set_asking(app: AppHandle, st: State<AgentState>, on: bool) -> Result<(), String> {
    if !on && st.controller.lock().unwrap().is_some() {
        return Err("End the session first: asking can't be turned off while an AI is connected".into());
    }
    safety::set_asking(on);
    note_exit(if on { "asking turned on in the menu" } else { "asking turned off in the menu" });
    publish(&app);
    Ok(())
}

/// The person asked for a new pairing code in the orb's menu: the old one stops working
#[tauri::command]
fn new_code(st: State<AgentState>) -> Result<(), String> {
    if st.controller.lock().unwrap().is_some() {
        return Err("A session is on: end it first".into());
    }
    if !matches!(*st.relay.lock().unwrap(), RelayState::Ready) {
        return Err("There is no code while the relay is not connected".into());
    }
    *st.code.lock().unwrap() = random_code();
    st.fixed_code.store(false, std::sync::atomic::Ordering::SeqCst);
    note_exit("code renewed in the menu");
    // The relay link starts over and registers the new code
    st.kick_relay.notify_one();
    Ok(())
}

#[tauri::command]
fn is_admin() -> bool {
    is_elevated()
}

#[tauri::command]
fn disconnect(st: State<AgentState>) {
    match st.controller.lock().unwrap().as_ref().map(|c| c.via) {
        Some(Via::Relay) => {
            // The person sent them away: a new code, so the old one can't bring them straight back
            *st.code.lock().unwrap() = random_code();
            st.fixed_code.store(false, std::sync::atomic::Ordering::SeqCst);
            st.kick_relay.notify_one()
        }
        Some(Via::Local) => st.kick_local.notify_one(),
        None => {}
    }
}

#[tauri::command]
fn quit(app: AppHandle) {
    note_exit("quitting: Quit was clicked twice in the orb's menu");
    app.exit(0);
}

pub fn run() {
    // Started by a browser as the extension's native host: only relay, no driver
    if browser_ext::relay_if_asked() {
        return;
    }
    // panic = "abort" ends the process at once: say what went wrong first
    std::panic::set_hook(Box::new(|p| note_exit(&format!("crashed: {p}"))));
    note_exit(&format!("started {}", env!("CARGO_PKG_VERSION")));
    let fixed = arg("--code")
        .filter(|c| c.len() == 6 && c.bytes().all(|b| b.is_ascii_digit()))
        .or_else(|| if cfg!(debug_assertions) { std::env::var("ASCTRL_CODE").ok() } else { None });
    let state = AgentState { fixed_code: fixed.is_some().into(), ctx: tools::Ctx::shared(), ..Default::default() };
    *state.code.lock().unwrap() = fixed.unwrap_or_else(random_code);
    *state.status.lock().unwrap() = json!({ "state": "connecting" });

    tauri::Builder::default()
        .manage(state)
        .manage(overlay::Overlay::default())
        .invoke_handler(tauri::generate_handler![
            get_status,
            get_question,
            respond,
            set_asking,
            new_code,
            is_admin,
            disconnect,
            quit,
            overlay::overlay_info,
            overlay::set_hit_regions
        ])
        .setup(|app| {
            let _ = APP.set(app.handle().clone());
            // The timeline of the desktop's windows, before anything waits on it
            events::start();
            // Whose input is whose: the person at the computer comes first
            presence::start();
            overlay::setup(app.handle());
            fx::init(app.handle().clone());
            tauri::async_runtime::spawn(link::relay_loop(app.handle().clone()));
            tauri::async_runtime::spawn(link::expire_codes(app.handle().clone()));
            tauri::async_runtime::spawn(link::local_server(app.handle().clone()));
            // The person's own browsers, through Asctrl's extension
            tauri::async_runtime::spawn(browser_ext::serve());
            Ok(())
        })
        // The overlay is the only window, and Tauri ends the program when the last window closes: an Alt+F4 that
        // reached it while it held the focus, or Windows closing it, took the whole driver down without a word.
        // It is never closed; the driver quits only from its menu, the Alt keys, or a restart as administrator.
        .on_window_event(|_, event| {
            if let tauri::WindowEvent::CloseRequested { api, .. } = event {
                api.prevent_close();
                note_exit("kept running: something asked the overlay window to close");
            }
        })
        .build(tauri::generate_context!())
        .expect("failed to start")
        .run(|_, event| match event {
            // No code: the last window went, not a quit the driver asked for
            tauri::RunEvent::ExitRequested { code: None, api, .. } => {
                api.prevent_exit();
                note_exit("kept running: the overlay window went away");
            }
            tauri::RunEvent::Exit => {
                note_exit("exited");
                crate::input::release_all();
                link::forget_local();
            }
            _ => {}
        });
}
