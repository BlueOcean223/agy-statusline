//! Lifecycle hook receiver. Hooks run synchronously inside the agent loop, so this only forwards
//! `{event, conversationId}` to the sidecar over UDP (fire-and-forget) and answers immediately.
//! All numbers come from the language_server API in the sidecar.

use crate::config::{find_app_data_dir, find_plugin_data_dir};
use serde_json::{Value, json};
use std::io::{self, Read, Write};
use std::net::UdpSocket;

fn is_valid_id(id: &str) -> bool {
    (8..=64).contains(&id.len()) && id.chars().all(|c| c.is_ascii_hexdigit() || c == '-')
}

fn poke_sidecar(event: &str, conv: &str) {
    let plugin_data = find_plugin_data_dir(&find_app_data_dir());
    let Ok(port) = std::fs::read_to_string(crate::live::port_file(&plugin_data)) else { return };
    let Ok(port) = port.trim().parse::<u16>() else { return };
    let Ok(sock) = UdpSocket::bind("127.0.0.1:0") else { return };
    let msg = json!({ "e": event, "c": conv }).to_string();
    let _ = sock.send_to(msg.as_bytes(), ("127.0.0.1", port));
}

pub fn run_hook() {
    let mut input = String::new();
    let _ = io::stdin().read_to_string(&mut input);
    let event: Value = serde_json::from_str(&input).unwrap_or(Value::Null);
    let event_name = event["hookEventName"].as_str().unwrap_or("");
    let conv_id = event["conversationId"].as_str().unwrap_or("");

    if is_valid_id(conv_id) {
        poke_sidecar(event_name, conv_id);
    }

    // Stop expects a decision; every other event expects an empty object.
    let out = if event_name == "Stop" { r#"{"decision":"allow_stop"}"# } else { "{}" };
    let _ = io::stdout().write_all(out.as_bytes());
    let _ = io::stdout().flush();
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Lifecycle events the sidecar acts on (see `live::Engine::on_hook`); `run_hook` answers each.
    const EVENTS: [&str; 4] = ["SessionStart", "PreInvocation", "PostInvocation", "Stop"];

    /// `hooks.json` is read by Antigravity, not by this binary, so a malformed entry fails silently
    /// at runtime (no live refresh after tool calls). Checks its shape: one named hook group with
    /// an `enabled` flag and, per lifecycle event, a list of command entries running `bin/agy-statusline hook`.
    #[test]
    fn hooks_json_has_the_expected_shape() {
        let v: Value = serde_json::from_str(include_str!("../hooks.json")).expect("hooks.json is valid JSON");
        let groups = v.as_object().expect("top level is an object of named hook groups");
        assert_eq!(groups.len(), 1, "one hook group");
        let (name, group) = groups.iter().next().unwrap();
        assert!(name.starts_with("agy-statusline"), "group named after the plugin: {name}");
        let group = group.as_object().expect("hook group is an object");
        assert_eq!(group.get("enabled"), Some(&Value::Bool(true)), "group has enabled: true");
        let mut seen = Vec::new();
        for (key, entries) in group {
            if key == "enabled" {
                continue;
            }
            assert!(EVENTS.contains(&key.as_str()), "unknown lifecycle event {key:?}");
            seen.push(key.as_str());
            let entries = entries.as_array().unwrap_or_else(|| panic!("{key}: a list of hook entries"));
            assert!(!entries.is_empty(), "{key}: at least one entry");
            for e in entries {
                let e = e.as_object().unwrap_or_else(|| panic!("{key}: entry is an object"));
                for field in e.keys() {
                    assert!(["type", "command", "timeout"].contains(&field.as_str()), "{key}: unknown field {field:?}");
                }
                assert_eq!(e.get("type").and_then(Value::as_str), Some("command"), "{key}: type is command");
                let cmd = e.get("command").and_then(Value::as_str).unwrap_or_default();
                assert_eq!(cmd, r#""bin/agy-statusline" hook"#, "{key}: runs the plugin binary's hook subcommand");
                let timeout = e.get("timeout").and_then(Value::as_u64);
                assert!(timeout.is_some_and(|t| (1..=30).contains(&t)), "{key}: timeout in seconds, 1..=30");
            }
        }
        seen.sort_unstable();
        let mut want = EVENTS.to_vec();
        want.sort_unstable();
        assert_eq!(seen, want, "every lifecycle event the sidecar uses is hooked");
    }
}
