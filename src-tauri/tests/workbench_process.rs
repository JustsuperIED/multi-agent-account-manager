//! Exercise the packaged executable's child entry point without starting Tauri.
#![cfg(not(any(target_os = "android", target_os = "ios")))]

use serde_json::{json, Value};
use std::io::{Read, Write};
use std::process::{Command, Stdio};

fn child(messages: &[Value]) -> Vec<Value> {
    let mut child = Command::new(env!("CARGO_BIN_EXE_multi-agent-account-manager"))
        .arg("--diehao-extension-host")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut input = child.stdin.take().unwrap();
    for message in messages {
        let bytes = serde_json::to_vec(message).unwrap();
        input
            .write_all(&(bytes.len() as u32).to_be_bytes())
            .unwrap();
        input.write_all(&bytes).unwrap();
    }
    drop(input);
    let output = child.wait_with_output().unwrap();
    assert!(output.status.success());
    let mut buf = output.stdout.as_slice();
    let mut replies = Vec::new();
    while !buf.is_empty() {
        let mut header = [0; 4];
        buf.read_exact(&mut header).unwrap();
        let len = u32::from_be_bytes(header) as usize;
        assert!(len <= buf.len());
        replies.push(serde_json::from_slice(&buf[..len]).unwrap());
        buf = &buf[len..];
    }
    replies
}

#[test]
fn preflight_does_not_execute_top_level_code() {
    assert_eq!(
        child(&[json!({"Check":"throw Error('not run')"})]),
        vec![json!({"Ok": null})]
    );
    assert!(child(&[json!({"Check":"invalid {"})])[0]["Err"].is_string());
}

#[test]
fn extension_worker_keeps_local_state_until_eof() {
    let script = r#"
        let counter = 0;
        globalThis.__dispatchExtension = async input => {
            counter += input.add;
            return [counter, typeof process, typeof fetch, typeof document];
        };
    "#;
    let messages = [
        json!({"Start":script}),
        json!({"Dispatch":{"add":2}}),
        json!({"Dispatch":{"add":3}}),
    ];
    let replies = child(&messages);
    assert_eq!(
        replies[1]["Ok"],
        json!([2, "undefined", "undefined", "undefined"])
    );
    assert_eq!(replies[2]["Ok"][0], 5);
    assert_eq!(child(&messages[..2])[1]["Ok"][0], 2);
}
