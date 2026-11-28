//! L5: what an action does to the world, asking the person at the computer before what can't be taken back, and
//! a record of what was done.
//!
//! Each action has an effect level:
//! - read: looks only (observe, screenshot, read_text, wait_for, ...).
//! - reversible: changes something that can be changed back (typing, clicking most things, moving windows).
//! - irreversible: can't be undone (delete, remove, erase, discard, uninstall, empty the trash, ...).
//! - external: goes out to someone else (send, submit, post, publish, pay, buy, place an order, transfer, ...).
//!
//! The level comes from what the action is aimed at (its target's words: the text named, or the name of the
//! control a reference stands for) and from what the caller declares (`effect`). A declaration can only raise
//! the level, never lower it. Besides clicks:
//! - A PowerShell command that deletes, formats, uninstalls, shuts down or changes the system's protection is
//!   irreversible; one that sends mail or posts to the web is external.
//! - Enter (typed with the text, or pressed) in a messaging program or in a message field sends: external.
//! - Restarting the computer is irreversible: what is open and unsaved goes.
//!
//! The levels that need the person's yes are set on this computer (`ASCTRL_CONFIRM`: "off", "external", or the
//! default "external,irreversible"), never by the caller. Asking shows on the overlay, with what is about to be
//! done; no answer in time is a no, and a no means nothing was done. Everything the AI may do is still checked
//! this way inside plans and programs, step by step.
//!
//! Every action (not the looking) is appended to %LOCALAPPDATA%\Asctrl\actions.log, one JSON line each: when, who
//! drove, the tool, its level, whether the person was asked and said yes, and how it went.
//! Typed text and values are recorded by their length only.

use crate::tools::Output;
use serde_json::{Value, json};
use std::io::Write;

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub enum Level {
    Read,
    Reversible,
    Irreversible,
    External,
}

impl Level {
    pub fn as_str(self) -> &'static str {
        match self {
            Level::Read => "read",
            Level::Reversible => "reversible",
            Level::Irreversible => "irreversible",
            Level::External => "external",
        }
    }

    fn parse(s: &str) -> Option<Level> {
        match s {
            "read" => Some(Level::Read),
            "reversible" => Some(Level::Reversible),
            "irreversible" => Some(Level::Irreversible),
            "external" => Some(Level::External),
            _ => None,
        }
    }
}

const LOOKING: [&str; 9] = ["observe", "screenshot", "read_text", "wait_for", "read_grid", "watch", "exec", "resume", "timeline"];

/// Words of things that go out to someone else
fn external_words() -> &'static regex::Regex {
    static R: std::sync::OnceLock<regex::Regex> = std::sync::OnceLock::new();
    R.get_or_init(|| {
        regex::Regex::new(r"(?i)\b(send|submit|post|publish|reply|tweet|pay|purchase|buy|checkout|check out|place order|confirm order|order now|transfer|donate|subscribe)\b|发送|提交|发布|发表|回复|支付|付款|购买|下单|结算|转账|捐赠|订阅").unwrap()
    })
}

/// Words of things that can't be undone
fn irreversible_words() -> &'static regex::Regex {
    static R: std::sync::OnceLock<regex::Regex> = std::sync::OnceLock::new();
    R.get_or_init(|| {
        regex::Regex::new(r"(?i)\b(delete|remove|erase|discard|uninstall|format|wipe|destroy|empty (the )?(trash|recycle bin)|permanently|reset|overwrite|revoke|close account|deactivate)\b|删除|移除|清空|丢弃|卸载|格式化|永久|重置|覆盖|注销").unwrap()
    })
}

/// PowerShell that can't be taken back
fn shell_irreversible() -> &'static regex::Regex {
    static R: std::sync::OnceLock<regex::Regex> = std::sync::OnceLock::new();
    R.get_or_init(|| {
        regex::Regex::new(r"(?i)(^|[\s;|&({])(remove-item|ri|rm|del|erase|rmdir|rd|clear-content|clear-recyclebin|format-volume|format-disk|clear-disk|initialize-disk|remove-partition|diskpart|format|stop-computer|restart-computer|shutdown|uninstall-package|uninstall-module|remove-appxpackage|remove-itemproperty|remove-localuser|disable-localuser|set-executionpolicy|bcdedit|vssadmin|takeown|stop-service|disable-netadapter|remove-netfirewallrule|set-mppreference|disable-computerrestore)(\.exe)?([\s;|&)]|$)|reg(\.exe)?\s+delete|msiexec(\.exe)?\s+/x|wbadmin\s+delete|cipher(\.exe)?\s+/w|netsh\s+advfirewall\s+set|icacls\b.*/(remove|reset|deny)").unwrap()
    })
}

/// PowerShell that sends something out
fn shell_external() -> &'static regex::Regex {
    static R: std::sync::OnceLock<regex::Regex> = std::sync::OnceLock::new();
    R.get_or_init(|| regex::Regex::new(r"(?i)send-mailmessage|(invoke-webrequest|invoke-restmethod|iwr|irm|curl|wget)\b[^\n]*(-method\s+(post|put|patch|delete)|\s-x\s*(post|put|patch|delete)|\s(-d|--data|-body|-infile)\b)").unwrap())
}

/// Where Enter sends a message: messaging programs, mail, and fields for a message, a reply or a comment
fn sends_on_enter() -> &'static regex::Regex {
    static R: std::sync::OnceLock<regex::Regex> = std::sync::OnceLock::new();
    R.get_or_init(|| {
        regex::Regex::new(r"(?i)微信|企业微信|wechat|\bqq\b|slack|teams|discord|telegram|whatsapp|signal|messenger|钉钉|dingtalk|飞书|feishu|lark|outlook|gmail|\bline\b|skype|\b(message|reply|comment|chat)\b|消息|回复|评论|聊天").unwrap()
    })
}

/// The title of the window an action goes to
fn window_title(args: &Value) -> String {
    match args.get("window") {
        Some(Value::String(s)) => s.clone(),
        Some(Value::Number(n)) => n.as_i64().map(|h| crate::winmgr::title_of(h as isize)).unwrap_or_default(),
        _ => crate::winmgr::title_of(crate::winmgr::foreground()),
    }
}

/// The words an action is aimed at: the text it names, else the name of the control its reference stands for
fn aimed_at(args: &Value) -> String {
    let t = args.get("target").or_else(|| args.get("from"));
    match t {
        Some(Value::String(s)) => {
            let r = s.trim().trim_start_matches('[').trim_end_matches(']');
            match r.strip_prefix('e').or_else(|| r.strip_prefix('E')).and_then(|d| d.parse::<u32>().ok()) {
                Some(n) => crate::uia::label_of(n).unwrap_or_else(|| s.clone()),
                None => s.clone(),
            }
        }
        Some(Value::Number(n)) => n.as_u64().and_then(|n| crate::uia::label_of(n as u32)).unwrap_or_default(),
        _ => String::new(),
    }
}

/// The level of `tool` with `args`, and what it is aimed at
pub fn level(tool: &str, args: &Value) -> (Level, String) {
    if LOOKING.contains(&tool) || (tool == "skills" && args["forget"].is_null() && args["import"].is_null()) || (tool == "clipboard" && args.get("text").is_none_or(Value::is_null)) {
        return (Level::Read, String::new());
    }
    let mut what = aimed_at(args);
    let mut l = Level::Reversible;
    if tool == "run_powershell" {
        let script = args.get("script").and_then(Value::as_str).unwrap_or("");
        what = script.lines().map(str::trim).find(|s| !s.is_empty()).unwrap_or("").chars().take(120).collect();
        if shell_irreversible().is_match(script) {
            l = Level::Irreversible;
        } else if shell_external().is_match(script) {
            l = Level::External;
        }
    }
    // Enter that sends: with the text, or pressed (alone or with ctrl, which sends in many messaging programs)
    let enter = match tool {
        "type_text" => args.get("enter").and_then(Value::as_bool) == Some(true) || args.get("text").and_then(Value::as_str).is_some_and(|t| t.ends_with('\n')),
        "press_keys" => args.get("keys").and_then(Value::as_str).is_some_and(|k| k.split_whitespace().any(|c| matches!(c.to_lowercase().as_str(), "enter" | "return" | "ctrl+enter" | "ctrl+return"))),
        _ => false,
    };
    if enter && (sends_on_enter().is_match(&window_title(args)) || sends_on_enter().is_match(&what)) {
        l = Level::External;
    }
    // Pressing, clicking, choosing: the words of what is pressed say what it does
    if matches!(tool, "click" | "mouse") && !what.is_empty() {
        if external_words().is_match(&what) {
            l = Level::External;
        } else if irreversible_words().is_match(&what) {
            l = Level::Irreversible;
        }
    }
    if tool == "restart_computer" && args.get("cancel").and_then(Value::as_bool) != Some(true) && args.get("prepareOnly").and_then(Value::as_bool) != Some(true) {
        l = Level::Irreversible;
        what = "Restart the computer".into();
    }
    if let Some(d) = args.get("effect").and_then(Value::as_str).and_then(Level::parse) {
        l = l.max(d);
    }
    (l, what)
}

/// Whether `l` needs the person's yes, by `ASCTRL_CONFIRM` as set on this computer
fn needs_yes_by(set: Option<&str>, l: Level) -> bool {
    let set = set.unwrap_or("external,irreversible").trim().to_lowercase();
    if set == "off" || set == "0" || set == "false" || set.is_empty() {
        return false;
    }
    set.split(',').any(|s| Level::parse(s.trim()) == Some(l))
}

/// The person's choice from the orb's menu, for as long as this driver runs; None: as `ASCTRL_CONFIRM` says
static ASKING: std::sync::Mutex<Option<bool>> = std::sync::Mutex::new(None);

/// Whether `l` needs a yes: `set` as `ASCTRL_CONFIRM` says, `chosen` as the person chose on the orb. Turned on
/// there, it asks about what `ASCTRL_CONFIRM` names, or about both levels when that is off.
fn needs_yes_with(set: Option<&str>, chosen: Option<bool>, l: Level) -> bool {
    match chosen {
        Some(false) => false,
        Some(true) if !needs_yes_by(set, Level::External) && !needs_yes_by(set, Level::Irreversible) => needs_yes_by(None, l),
        _ => needs_yes_by(set, l),
    }
}

fn needs_yes(l: Level) -> bool {
    needs_yes_with(std::env::var("ASCTRL_CONFIRM").ok().as_deref(), *ASKING.lock().unwrap(), l)
}

/// Whether anything asks first now, for the orb's menu
pub fn asking() -> bool {
    needs_yes(Level::External) || needs_yes(Level::Irreversible)
}

/// The person turned asking on or off on the orb (the caller makes sure no AI is connected to turn it off)
pub fn set_asking(on: bool) {
    *ASKING.lock().unwrap() = Some(on);
}

/// Before an action: ask the person when its level needs it. Whether they were asked and said yes, and the reply
/// to give instead when the action must not go ahead.
pub async fn gate(tool: &str, args: &Value, l: Level, what: &str) -> (Option<bool>, Option<Output>) {
    if !needs_yes(l) {
        return (None, None);
    }
    let shown = describe(tool, args, what);
    if crate::confirm_act(&shown, l.as_str()).await {
        return (Some(true), None);
    }
    let why = if l == Level::External { "it sends something out to someone else" } else { "it can't be undone" };
    let mut o = crate::tools::fail(format!(
        "The person at the computer did not allow this ({why}): {shown}. Nothing was done. Ask them, or do something else."
    ));
    o.data = Some(json!({ "refused": true, "effect": l.as_str() }));
    (Some(false), Some(o))
}

/// What is about to be done, in words for the person at the computer
fn describe(tool: &str, args: &Value, what: &str) -> String {
    let win = match args.get("window") {
        Some(Value::String(s)) => s.clone(),
        Some(Value::Number(n)) => n.as_i64().map(|h| crate::winmgr::title_of(h as isize)).unwrap_or_default(),
        _ => String::new(),
    };
    let in_win = if win.is_empty() { String::new() } else { format!(" in \"{}\"", crate::uia::clip(&win, 60)) };
    let verb = match tool {
        "click" | "mouse" => "Click",
        "type_text" => "Type and press Enter in",
        "set_value" => "Set",
        "press_keys" => "Press Enter",
        "run_powershell" => "Run the command",
        "restart_computer" => return "Restart the computer (anything open and unsaved is lost)".into(),
        _ => tool,
    };
    if what.is_empty() { format!("{verb}{in_win}") } else { format!("{verb} \"{}\"{in_win}", crate::uia::clip(what, 80)) }
}

/// After an action: one line in the log
pub fn record(tool: &str, args: &Value, l: Level, asked: Option<bool>, out: &Output, elapsed: std::time::Duration) {
    if l == Level::Read {
        return;
    }
    // Only keep counts. Targets, command lines, form values and result text can all contain user data.
    let mut summary = serde_json::Map::new();
    for key in ["text", "value", "content", "data", "script"] {
        if let Some(s) = args[key].as_str() {
            summary.insert(key.into(), json!(format!("<{} characters>", s.chars().count())));
        }
    }
    for key in ["steps", "actions", "fields"] {
        if let Some(items) = args[key].as_array() {
            summary.insert(key.into(), json!(items.len()));
        }
    }
    // A plan run as a program: how many steps, not what they say
    if let Some(items) = args["plan"]["steps"].as_array() {
        summary.insert("plan".into(), json!(items.len()));
    }
    let line = json!({
        "at": std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0),
        "by": crate::controller_name(),
        "tool": tool,
        "args": summary,
        "effect": l.as_str(),
        "asked": asked,
        "elapsedMs": elapsed.as_millis() as u64,
        "ok": out.ok,
        "channel": out.data.as_ref().and_then(|d| d.get("channel")).cloned(),
    });
    let Some(base) = std::env::var_os("LOCALAPPDATA") else { return };
    let dir = std::path::PathBuf::from(base).join("Asctrl");
    let file = std::env::var_os("ASCTRL_ACTION_LOG").filter(|path| !path.is_empty()).map(std::path::PathBuf::from).unwrap_or_else(|| dir.join("actions.log"));
    let _ = std::fs::create_dir_all(file.parent().unwrap_or(&dir));
    // Kept to about 20 MB: the older half moves aside
    static LOG_WRITE: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _guard = LOG_WRITE.lock().unwrap_or_else(|e| e.into_inner());
    if std::fs::metadata(&file).map(|m| m.len() > 10 << 20).unwrap_or(false) {
        let _ = std::fs::rename(&file, file.with_extension("log.1"));
    }
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(&file) {
        let _ = writeln!(f, "{line}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn levels_come_from_the_words_and_declarations_only_raise_them() {
        let l = |tool: &str, a: Value| level(tool, &a).0;
        assert_eq!(l("observe", json!({})), Level::Read);
        assert_eq!(l("click", json!({ "target": "Save" })), Level::Reversible);
        assert_eq!(l("click", json!({ "target": "Send" })), Level::External);
        assert_eq!(l("click", json!({ "target": "Place order" })), Level::External);
        assert_eq!(l("click", json!({ "target": "发送" })), Level::External);
        assert_eq!(l("click", json!({ "target": "Delete account" })), Level::Irreversible);
        assert_eq!(l("click", json!({ "target": "清空回收站", "mode": "direct" })), Level::Irreversible);
        // Whole words: "Sender" is not "send", "Postcode" is not "post"
        assert_eq!(l("click", json!({ "target": "Sender" })), Level::Reversible);
        assert_eq!(l("click", json!({ "target": "Postcode" })), Level::Reversible);
        // A declaration raises the level, never lowers it
        assert_eq!(l("click", json!({ "target": "OK", "effect": "external" })), Level::External);
        assert_eq!(l("click", json!({ "target": "Send", "effect": "reversible" })), Level::External);
        // Typing is reversible; the button that sends it is what is checked
        assert_eq!(l("type_text", json!({ "target": "Search", "text": "hi" })), Level::Reversible);
        // ... unless Enter goes with it in a messaging program or a message field
        assert_eq!(l("type_text", json!({ "target": "Type a message", "text": "hi", "enter": true })), Level::External);
        assert_eq!(l("press_keys", json!({ "keys": "enter", "window": "微信" })), Level::External);
        assert_eq!(l("press_keys", json!({ "keys": "enter", "window": "Notepad" })), Level::Reversible);
        assert_eq!(l("type_text", json!({ "target": "Search", "text": "cats", "enter": true, "window": "Google Chrome" })), Level::Reversible);
        // The shell: what deletes, formats or shuts down; what posts or mails
        let sh = |s: &str| l("run_powershell", json!({ "script": s }));
        assert_eq!(sh("Get-ChildItem C:\\"), Level::Reversible);
        assert_eq!(sh("Remove-Item -Recurse C:\\temp\\x"), Level::Irreversible);
        assert_eq!(sh("Get-Process | ? CPU -gt 10; rm .\\out.txt"), Level::Irreversible);
        assert_eq!(sh("shutdown /s /t 0"), Level::Irreversible);
        assert_eq!(sh("reg delete HKCU\\Software\\X /f"), Level::Irreversible);
        assert_eq!(sh("Get-Item .\\format.txt"), Level::Reversible);
        assert_eq!(sh("Invoke-RestMethod https://x.example/api -Method Post -Body $b"), Level::External);
        assert_eq!(sh("Invoke-RestMethod https://x.example/api"), Level::Reversible);
        assert_eq!(sh("Send-MailMessage -To a@b.c -Subject hi"), Level::External);
        // Restarting loses what is unsaved; cancelling or only preparing does not
        assert_eq!(l("restart_computer", json!({})), Level::Irreversible);
        assert_eq!(l("restart_computer", json!({ "cancel": true })), Level::Reversible);
    }

    #[test]
    fn the_person_is_asked_about_what_cant_be_undone_unless_this_computer_says_otherwise() {
        // Default: external and irreversible
        assert!(needs_yes_by(None, Level::External));
        assert!(needs_yes_by(None, Level::Irreversible));
        assert!(!needs_yes_by(None, Level::Reversible));
        assert!(!needs_yes_by(None, Level::Read));
        // Off
        for off in ["off", "OFF", "0", "false", " "] {
            assert!(!needs_yes_by(Some(off), Level::External), "{off:?}");
        }
        // Only what goes out
        assert!(needs_yes_by(Some("external"), Level::External));
        assert!(!needs_yes_by(Some("external"), Level::Irreversible));
    }

    #[test]
    fn the_switch_on_the_orb_overrides_the_setting_while_the_driver_runs() {
        // Not touched: as ASCTRL_CONFIRM says
        assert!(needs_yes_with(Some("external"), None, Level::External));
        assert!(!needs_yes_with(Some("external"), None, Level::Irreversible));
        // Off on the orb: nothing asks
        assert!(!needs_yes_with(None, Some(false), Level::Irreversible));
        // On: keeps a narrower setting, and asks about both when the setting was off
        assert!(!needs_yes_with(Some("external"), Some(true), Level::Irreversible));
        assert!(needs_yes_with(Some("off"), Some(true), Level::Irreversible));
        assert!(needs_yes_with(Some("off"), Some(true), Level::External));
        assert!(!needs_yes_with(Some("off"), Some(true), Level::Reversible));
    }
}
