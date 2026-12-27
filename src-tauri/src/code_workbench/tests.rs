use super::runtime::*;
use serde_json::{json, Value};
use std::{
    fs,
    io::{BufRead, BufReader, Write},
    path::PathBuf,
    process::{Command, Stdio},
};
use uuid::Uuid;

struct Temp(PathBuf);
impl Temp {
    fn new() -> Self {
        Self(std::env::temp_dir().join(format!("code-test-{}", Uuid::new_v4())))
    }
}
impl Drop for Temp {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn wrong_archive_is_rejected_before_extraction() {
    let tmp = Temp::new();
    assert!(install(&tmp.0, b"wrong package".to_vec()).is_err());
    assert!(!tmp.0.exists());
}

#[test]
fn bridge_never_accepts_raw_commands_or_paths() {
    for req in [
        json!({"kind":"extensions","path":"not-allowed"}),
        json!({"kind":"eval","script":"not-allowed"}),
        json!({"kind":"message","text":"hi","account":"private"}),
        json!({"kind":"command","command":"any"}),
    ] {
        assert!(serde_json::from_value::<Intent>(req).is_err());
    }
}

#[test]
fn verified_sample_matches_the_checked_in_source() {
    let mut archive = zip::ZipArchive::new(std::io::Cursor::new(include_bytes!(
        "../../../examples/code-text-lab.vsix"
    )))
    .unwrap();
    use std::io::Read;
    let mut script = String::new();
    archive
        .by_name("extension/extension.js")
        .unwrap()
        .read_to_string(&mut script)
        .unwrap();
    assert_eq!(
        script.replace("\r\n", "\n"),
        include_str!("../../../examples/code-text-lab/extension.js").replace("\r\n", "\n")
    );
    let packaged: Value =
        serde_json::from_reader(archive.by_name("extension/package.json").unwrap()).unwrap();
    let source: Value =
        serde_json::from_str(include_str!("../../../examples/code-text-lab/package.json")).unwrap();
    for field in [
        "publisher",
        "name",
        "version",
        "main",
        "contributes",
        "diehao",
    ] {
        assert_eq!(packaged[field], source[field]);
    }
}

#[test]
#[ignore = "requires a pinned VSCodium archive, Python Playwright and Chromium"]
fn code_oss_end_to_end() {
    let tmp = Temp::new();
    let archive = std::env::var_os("DIEHAO_TEST_CODE_ARCHIVE").expect("DIEHAO_TEST_CODE_ARCHIVE");
    install(&tmp.0, fs::read(archive).unwrap()).unwrap();
    let mut runtime = Runtime::new(tmp.0.clone());
    runtime.sample().unwrap();
    let (port, token, folder) = runtime.start().unwrap();
    let url = editor_url(port, &token, &folder).unwrap();
    assert!(runtime
        .send(&Intent::Command {
            owner: "diehao.fake".into(),
            command: "file.unknown".into(),
            text: None
        })
        .is_err());
    assert!(runtime
        .send(&Intent::Message {
            text: "x".repeat(256 * 1024 + 1)
        })
        .is_err());
    let mut test = Command::new(std::env::var_os("PYTHON").unwrap_or_else(|| "python3".into()))
        .arg("-c")
        .arg(include_str!("../../../scripts/verify-code-workbench.py"))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut pipe = test.stdin.take().unwrap();
    writeln!(pipe, "{}", json!(url.as_str())).unwrap();
    for line in BufReader::new(test.stdout.take().unwrap()).lines() {
        let intent: Option<Intent> = serde_json::from_str(&line.unwrap()).unwrap();
        if let Some(intent) = intent {
            runtime.send(&intent).unwrap();
        }
        writeln!(pipe, "{}", runtime.status().unwrap()).unwrap();
    }
    assert!(test.wait().unwrap().success());
    runtime.stop();
    let status = runtime.status().unwrap();
    assert_eq!(status["output"]["text"], "来自 Webview");
    assert_eq!(status["running"], false);
    runtime
        .clear(status["output"]["id"].as_str().unwrap())
        .unwrap();
    assert!(runtime.status().unwrap()["output"].is_null());
    assert!(fs::read_dir(&tmp.0)
        .unwrap()
        .flatten()
        .all(|e| !e.file_name().to_string_lossy().starts_with("session-")));
}
