use super::*;
use std::fs;

const DEMO: &str = include_str!("../../../examples/message-lab.dhx.json");

struct Fixture(PathBuf);
impl Fixture {
    fn new() -> Self {
        Self(std::env::temp_dir().join(uuid::Uuid::new_v4().to_string()))
    }
    fn open(&self) -> Host {
        Host::open(self.0.clone()).unwrap()
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn install(h: &mut Host, raw: &str) -> Value {
    let preview = h.handle(Request::Preview { raw: raw.into() }).unwrap();
    h.handle(Request::Install {
        raw: raw.into(),
        digest: preview["digest"].as_str().unwrap().to_owned(),
    })
    .unwrap()
}

fn run(h: &mut Host, command: &str, message: Option<&str>) -> Result<String, String> {
    let response = h.handle(Request::Run {
        command: command.into(),
        message: message.map(str::to_owned),
        input: None,
    })?;
    Ok(response["panel"]["text"].as_str().unwrap().to_string())
}

#[test]
fn sample_commands_settings_and_storage_survive_restart() {
    let f = Fixture::new();
    let mut h = f.open();
    let id = "sample.message-lab";
    let snap = install(&mut h, DEMO);
    assert_eq!(snap["items"][0]["active"], false);
    assert!(run(
        &mut h,
        "sample.message-lab.summary",
        Some("not for palette")
    )
    .is_err());
    assert!(run(&mut h, "sample.message-lab.count", None).is_err());
    let text = run(&mut h, "sample.message-lab.count", Some("你 好🌱")).unwrap();
    assert!(text.contains("3 个字符"));
    assert_eq!(h.handle(Request::List).unwrap()["items"][0]["active"], true);
    h.handle(Request::Configure {
        id: id.into(),
        settings: serde_json::from_value(json!({"spaces":true})).unwrap(),
    })
    .unwrap();
    drop(h);
    let mut h = f.open();
    let text = run(&mut h, "sample.message-lab.count", Some("你 好🌱")).unwrap();
    assert!(text.contains("4 个字符") && text.contains("2 次"));
    h.handle(Request::Toggle {
        id: id.into(),
        enabled: false,
    })
    .unwrap();
    assert!(run(&mut h, "sample.message-lab.summary", None).is_err());
    h.handle(Request::Uninstall { id: id.into() }).unwrap();
    assert_eq!(f.open().handle(Request::List).unwrap()["items"], json!([]));
}

#[test]
fn reject_unapproved_or_inconsistent_packages() {
    let f = Fixture::new();
    let mut h = f.open();
    let digest = h.handle(Request::Preview { raw: DEMO.into() }).unwrap()["digest"]
        .as_str()
        .unwrap()
        .to_owned();
    assert!(h
        .handle(Request::Install {
            raw: format!("{DEMO} "),
            digest
        })
        .is_err());
    let original: Value = serde_json::from_str(DEMO).unwrap();
    for (key, val) in [
        ("permissions", json!([])),
        ("permissions", json!(["not-a-permission"])),
        ("activationEvents", json!(["onDidSendMessage"])),
        ("id", json!("../other")),
        ("id", json!("foo.bar")),
        ("schema", json!("diehao.extension/2")),
    ] {
        let mut pkg = original.clone();
        pkg["manifest"][key] = val;
        assert!(
            h.handle(Request::Preview {
                raw: pkg.to_string()
            })
            .is_err(),
            "{key}"
        );
    }
    install(&mut h, DEMO);
    let raw = DEMO.replace("sample.message-lab", "another.extension");
    let (_, digest) = manifest::Package::parse(&raw).unwrap();
    assert!(h.handle(Request::Install { raw, digest }).is_err());
    assert_eq!(
        h.handle(Request::List).unwrap()["items"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
}

fn fixture(code: &str) -> String {
    json!({"manifest":{"schema":"diehao.extension/1","id":"test.life","name":"Test","version":"1.0.0",
        "permissions":["chat.readSentMessages","storage"],
        "activationEvents":["onDidSendMessage"],
        "contributes":{"commands":[{"command":"test.life.get","title":"Get","menu":"commandPalette"}]}},
        "code":code}).to_string()
}

#[test]
fn async_events_activation_cleanup_and_isolation() {
    let f = Fixture::new();
    let mut h = f.open();
    let raw = fixture(
        r#"
      const api = require("diehao");
      let state, count = 0;
      exports.activate = async ctx => {
        state = ctx.storage;
        const sub = api.chat.onDidSendMessage(() => { count += 50; });
        sub.dispose();
        api.chat.onDidSendMessage(async e => { await Promise.resolve(); count++; });
        let blocked = false;
        try { globalThis.eval("1+1"); } catch { blocked = true; }
        api.commands.registerCommand("test.life.get", () => [count, state.get("closed",0), typeof fetch, typeof process, blocked]);
      };
      exports.deactivate = () => state.update("closed",state.get("closed",0)+1);
    "#,
    );
    install(&mut h, &raw);
    h.event(Event::OnDidSendMessage, json!({"text":"hello"}));
    h.event(Event::OnDidSendMessage, json!({"text":"again"}));
    assert_eq!(
        run(&mut h, "test.life.get", None).unwrap(),
        r#"[2,0,"undefined","undefined",true]"#
    );
    h.handle(Request::Reload {
        id: "test.life".into(),
    })
    .unwrap();
    assert!(run(&mut h, "test.life.get", None)
        .unwrap()
        .starts_with("[0,1,"));
    h.handle(Request::Toggle {
        id: "test.life".into(),
        enabled: false,
    })
    .unwrap();
    h.event(Event::OnDidSendMessage, json!({"text":"disabled"}));
    h.handle(Request::Toggle {
        id: "test.life".into(),
        enabled: true,
    })
    .unwrap();
    assert!(run(&mut h, "test.life.get", None)
        .unwrap()
        .starts_with("[0,2,"));
}

#[test]
fn activation_failure_and_storage_limit_do_not_break_other_extensions() {
    let f = Fixture::new();
    let mut h = f.open();
    install(&mut h, DEMO);
    for code in [
        "throw Error('top level');",
        "exports.activate=()=>Promise.reject(Error('fail'))",
        "exports.activate=()=>new Promise(()=>{})",
        "exports.activate=()=>{}",
        "exports.activate=ctx=>require('diehao').commands.registerCommand('test.life.get',()=>ctx.storage.update('data','x'.repeat(66000)))",
    ] {
        install(&mut h,&fixture(code));
        assert!(run(&mut h,"test.life.get",None).is_err());
        assert!(run(&mut h,"sample.message-lab.summary",None).is_ok());
    }
}

#[test]
fn agent_call_requires_permission_consent_and_same_live_instance() {
    let f = Fixture::new();
    let mut h = f.open();
    let raw = fixture(
        r#"
        const dh = require("diehao");
        exports.activate = () => dh.commands.registerCommand("test.life.get", async () => {
          const reply = await dh.agents.invoke({prompt:"hello"});
          return "result: " + reply.text;
        });
    "#,
    );
    install(&mut h, &raw);
    assert!(run(&mut h, "test.life.get", None).is_err());
    let mut pkg: Value = serde_json::from_str(&raw).unwrap();
    pkg["manifest"]["permissions"] = json!(["agents.invoke", "chat.readSentMessages"]);
    install(&mut h, &pkg.to_string());
    let id = "test.life".to_owned();
    let cmd = || Request::Run {
        command: "test.life.get".into(),
        message: None,
        input: None,
    };
    let pending = h.handle(cmd()).unwrap();
    let token = pending["approval"]["token"].as_str().unwrap().to_owned();
    let take = || Request::Take {
        id: id.clone(),
        token: token.clone(),
    };
    let resume = || Request::Resume {
        id: id.clone(),
        token: token.clone(),
        text: "world".into(),
    };
    assert!(h.handle(cmd()).is_err());
    assert!(h.handle(resume()).is_err());
    assert!(h
        .handle(Request::Take {
            id: id.clone(),
            token: "wrong".into()
        })
        .is_err());
    assert_eq!(h.handle(take()).unwrap(), "hello");
    assert!(h.handle(take()).is_err());
    assert_eq!(
        h.handle(resume()).unwrap()["panel"]["text"],
        "result: world"
    );
    assert!(h.handle(resume()).is_err());
    let next = h.handle(cmd()).unwrap();
    h.handle(Request::Reload { id: id.clone() }).unwrap();
    assert!(h
        .handle(Request::Take {
            id,
            token: next["approval"]["token"].as_str().unwrap().into()
        })
        .is_err());
    for op in ["take", "resume"] {
        let mut obj = json!({"op":op,"id":"test.life","token":"token"});
        if op == "resume" {
            obj["text"] = json!("fake");
        }
        assert!(serde_json::from_value::<Request>(obj).is_err());
    }
}

#[tokio::test]
async fn worker_routes_only_opted_in_events_and_enforces_channel_policy() {
    let f = Fixture::new();
    let disabled = Workbench::new(f.0.clone(), false, |_| {});
    assert!(disabled.request(Request::List).await.is_err());
    let worker = Workbench::new(f.0.clone(), true, |_| {});
    let mut pkg: Value = serde_json::from_str(&fixture(
        r#"
      const dh = require('diehao');
      exports.activate = ctx => {
        dh.window.showInformationMessage("started");
        dh.chat.onDidSendMessage(e => dh.window.showInformationMessage(e.scope));
        dh.accounts.onDidChangeActiveAccount(e => dh.window.showInformationMessage(e.providerId));
        dh.commands.registerCommand("test.life.get", () => "OK");
      };
    "#,
    ))
    .unwrap();
    pkg["manifest"]["permissions"] =
        json!(["chat.readSentMessages", "accounts.readActiveProvider"]);
    pkg["manifest"]["activationEvents"] = json!([
        "onStartupFinished",
        "onDidSendMessage",
        "onDidChangeActiveAccount"
    ]);
    let raw = pkg.to_string();
    let preview = worker
        .request(Request::Preview { raw: raw.clone() })
        .await
        .unwrap();
    let snapshot = worker
        .request(Request::Install {
            raw,
            digest: preview["digest"].as_str().unwrap().into(),
        })
        .await
        .unwrap();
    assert_eq!(snapshot["items"][0]["lastEvent"]["text"], "started");
    worker.sent("group", "text");
    assert_eq!(
        worker.request(Request::List).await.unwrap()["items"][0]["lastEvent"]["text"],
        "group"
    );
    worker
        .request(Request::AccountChanged {
            provider: Some("muse".into()),
        })
        .await
        .unwrap();
    assert_eq!(
        worker.request(Request::List).await.unwrap()["items"][0]["lastEvent"]["text"],
        "muse"
    );
    worker.shutdown();
}

const DESK: &str = include_str!("../../../examples/writing-desk.dhx.json");

fn send(h: &mut Host, req: Value) -> Result<Value, String> {
    h.handle(serde_json::from_value(req).unwrap())
}

fn open_desk(h: &mut Host) -> Value {
    send(h, json!({"op":"run","command":"sample.writing-desk.open"})).unwrap()
}

fn submit(panel: &Value, action: &str, draft: &str) -> Value {
    json!({"op":"submitView","id":panel["id"],"token":panel["approval"]["token"],
        "action":action,"values":{"draft":draft,"format":"保留换行"}})
}

fn allow_command(panel: &Value) -> Value {
    json!({"op":"approveCommand","id":panel["id"],"token":panel["approval"]["token"]})
}

#[test]
fn interactive_views_validate_fields_and_use_single_use_tokens() {
    let f = Fixture::new();
    let mut h = f.open();
    install(&mut h, DESK);
    let panel = open_desk(&mut h);
    assert_eq!(panel["approval"]["kind"], "view");
    assert!(send(&mut h, allow_command(&panel)).is_err());
    let submit_once = submit(&panel, "format-text", "  hello  ");
    for (key, value) in [
        ("other", ""),
        ("format", "other option"),
        ("draft", &"a".repeat(8193)),
    ] {
        let mut invalid = submit_once.clone();
        invalid["values"][key] = json!(value);
        assert!(send(&mut h, invalid).is_err());
    }
    assert!(send(&mut h, submit(&panel, "missing", "")).is_err());
    let edited = send(&mut h, submit_once.clone()).unwrap();
    assert!(send(&mut h, submit_once).is_err());
    assert_eq!(edited["approval"]["controls"][0]["value"], "hello");
    let output = send(&mut h, submit(&edited, "finish", "<script>")).unwrap();
    assert_eq!(output["panel"]["text"], "<script>");
    assert!(output["approval"].is_null());
}

#[test]
fn exported_commands_require_both_grants_and_confirmation_of_the_same_package() {
    let f = Fixture::new();
    let mut h = f.open();
    install(&mut h, DESK);
    let request_stats = |h: &mut Host| {
        let panel = open_desk(h);
        send(h, submit(&panel, "stats", "你好!")).unwrap()
    };
    let close = |h: &mut Host, panel: &Value| {
        send(h, submit(panel, "finish", "done")).unwrap();
    };
    let no_target = request_stats(&mut h);
    assert_eq!(no_target["approval"]["kind"], "view");
    close(&mut h, &no_target);
    let unshared = DEMO.replace("sample.writing-desk", "sample.other");
    install(&mut h, &unshared);
    let denied = request_stats(&mut h);
    assert_eq!(denied["approval"]["kind"], "view");
    close(&mut h, &denied);
    install(&mut h, DEMO);
    let req = request_stats(&mut h);
    assert_eq!(req["approval"]["kind"], "command");
    assert_eq!(req["approval"]["args"], json!({"input":"你好!"}));
    assert_eq!(
        h.handle(Request::List).unwrap()["items"][0]["active"],
        false
    );
    assert!(h
        .handle(Request::Take {
            id: "sample.writing-desk".into(),
            token: req["approval"]["token"].as_str().unwrap().into()
        })
        .is_err());
    install(&mut h, &format!("{DEMO} "));
    let changed = send(&mut h, allow_command(&req)).unwrap();
    assert!(changed["approval"]["controls"][5]["text"]
        .as_str()
        .unwrap()
        .contains("不可用"));
    close(&mut h, &changed);
    let req = request_stats(&mut h);
    let result = send(&mut h, allow_command(&req)).unwrap();
    assert!(result["approval"]["controls"][5]["text"]
        .as_str()
        .unwrap()
        .contains("3 个字符"));
    assert!(send(&mut h, allow_command(&req)).is_err());
    close(&mut h, &result);
    assert!(run(&mut h, "sample.message-lab.summary", None)
        .unwrap()
        .contains("1 次"));
    h.handle(Request::Toggle {
        id: "sample.message-lab".into(),
        enabled: false,
    })
    .unwrap();
    let disabled = request_stats(&mut h);
    assert_eq!(disabled["approval"]["kind"], "view");
    close(&mut h, &disabled);
}

#[test]
fn validate_imports_exports_and_rpc_payloads_in_rust() {
    let f = Fixture::new();
    let mut h = f.open();
    for bad in [
        DESK.replace("\"commands.call\"", "\"storage\""),
        DESK.replace("sample.message-lab.analyze", "sample.writing-desk.open"),
        DESK.replace("sample.message-lab.analyze", "sample.message-lab.*"),
        DEMO.replace("sample.writing-desk", "sample.message-lab"),
        DEMO.replace("\"tool\"", "\"chatMessage\""),
    ] {
        assert!(h.handle(Request::Preview { raw: bad }).is_err());
    }
    // A script can alter its JS manifest. Rust must independently validate host requests.
    let mut pkg: Value = serde_json::from_str(DESK).unwrap();
    pkg["manifest"]["permissions"] = json!([]);
    pkg["manifest"]["imports"] = json!([]);
    let manifest: manifest::Manifest = serde_json::from_value(pkg["manifest"].clone()).unwrap();
    for rpc in [
        json!({"kind":"view","title":"Test","controls":[{"type":"button","key":"ok","label":"ok"}]}),
        json!({"kind":"command","command":"sample.message-lab.analyze","args":{}}),
        json!({"kind":"agent","prompt":"secret"}),
    ] {
        assert!(serde_json::from_value::<rpc::Rpc>(rpc)
            .unwrap()
            .validate(&manifest)
            .is_err());
    }
    let (pkg, _) = manifest::Package::parse(DESK).unwrap();
    for controls in [
        json!([{"type":"button","key":"go","label":"ok"},{"type":"input","key":"go","label":"input"}]),
        json!([{"type":"text","text":"no action"}]),
        json!([{"type":"button","key":"a","label":"ok","html":"<img>"}]),
        json!([{"type":"button","key":"go","label":"ok"},{"type":"html","text":"<script>"}]),
    ] {
        let rpc = json!({"kind":"view","title":"title","controls":controls});
        assert!(serde_json::from_value::<rpc::Rpc>(rpc)
            .map(|r| r.validate(&pkg.manifest).is_err())
            .unwrap_or(true));
    }
}

#[test]
fn every_agent_step_requires_a_new_approval() {
    let f = Fixture::new();
    let mut h = f.open();
    let raw = fixture(
        r#"
        const dh = require("diehao");
        exports.activate = () => dh.commands.registerCommand("test.life.get", async () => {
            const first = await dh.agents.invoke({prompt:"first"});
            const second = await dh.agents.invoke({prompt:first.text});
            return second.text;
        });
    "#,
    )
    .replace("\"storage\"", "\"agents.invoke\"");
    install(&mut h, &raw);
    let mut pending = send(&mut h, json!({"op":"run","command":"test.life.get"})).unwrap();
    let mut tokens = std::collections::BTreeSet::new();
    for (expected, reply) in [("first", "second"), ("second", "third")] {
        let token = pending["approval"]["token"].as_str().unwrap().to_owned();
        assert!(tokens.insert(token.clone()));
        let take = || Request::Take {
            id: "test.life".into(),
            token: token.clone(),
        };
        let resume = || Request::Resume {
            id: "test.life".into(),
            token: token.clone(),
            text: reply.into(),
        };
        assert_eq!(h.handle(take()).unwrap(), expected);
        assert!(h.handle(take()).is_err());
        pending = h.handle(resume()).unwrap();
        assert!(h.handle(resume()).is_err());
    }
    assert_eq!(pending["panel"]["text"], "third");
}

#[test]
fn completed_reply_event_has_separate_consent() {
    let f = Fixture::new();
    let mut h = f.open();
    let raw = fixture(
        r#"
        const dh = require("diehao");
        exports.activate = () => {
            let last = "";
            dh.chat.onDidReceiveMessage(e => { last = e.scope + "/" + e.text; });
            dh.commands.registerCommand("test.life.get", () => last);
        };
    "#,
    )
    .replace("onDidSendMessage", "onDidReceiveMessage");
    assert!(h.handle(Request::Preview { raw: raw.clone() }).is_err());
    install(
        &mut h,
        &raw.replace("chat.readSentMessages", "chat.readReceivedMessages"),
    );
    h.event(
        Event::OnDidSendMessage,
        json!({"scope":"group","text":"outgoing"}),
    );
    assert_eq!(run(&mut h, "test.life.get", None).unwrap(), "");
    h.event(
        Event::OnDidReceiveMessage,
        json!({"scope":"direct","text":"hello"}),
    );
    assert_eq!(run(&mut h, "test.life.get", None).unwrap(), "direct/hello");
}

#[test]
fn remote_handlers_cannot_chain_interactive_calls_or_leak_errors() {
    let f = Fixture::new();
    let mut h = f.open();
    let mut target: Value = serde_json::from_str(DEMO).unwrap();
    target["manifest"]["permissions"] = json!(["agents.invoke"]);
    let command = target["manifest"]["contributes"]["commands"][3].clone();
    target["manifest"]["contributes"]["commands"] = json!([command]);
    target["code"] = json!(
        r#"
        const dh = require("diehao");
        exports.activate = () => dh.tools.registerTool("sample.message-lab.analyze", () => {
          return dh.agents.invoke({prompt:"private target data"});
        });
    "#
    );
    install(&mut h, &target.to_string());
    install(&mut h, DESK);
    let panel = open_desk(&mut h);
    let req = send(&mut h, submit(&panel, "stats", "hi")).unwrap();
    let result = send(&mut h, allow_command(&req)).unwrap();
    assert_eq!(result["approval"]["kind"], "view");
    assert!(!result.to_string().contains("private target data"));
    assert!(!h.handle(Request::List).unwrap()["items"][0]["error"].is_null());
}

#[test]
fn missing_command_retry_loop_has_a_budget_and_releases_the_caller() {
    let f = Fixture::new();
    let mut h = f.open();
    let mut pkg: Value = serde_json::from_str(DESK).unwrap();
    pkg["code"] = json!(
        r#"
      const dh = require("diehao");
      exports.activate = () => dh.commands.registerCommand("sample.writing-desk.open", async () => {
        while (true) {
          try { await dh.commands.executeCommand("sample.message-lab.analyze", {input:"test"}); }
          catch {}
        }
      });
    "#
    );
    install(&mut h, &pkg.to_string());
    let err = send(
        &mut h,
        json!({"op":"run","command":"sample.writing-desk.open"}),
    )
    .unwrap_err();
    assert!(err.contains("32"));
    assert_eq!(
        h.handle(Request::List).unwrap()["items"][0]["active"],
        false
    );
}

const SHELF: &str = include_str!("../../../examples/snippet-shelf.dhx.json");
const OPEN: &str = "sample.snippet-shelf.open";
const INSERT: &str = "sample.snippet-shelf.insert";
const RECENT: &str = "sample.snippet-shelf.recent";

#[test]
fn mounted_pages_coexist_with_commands_and_validate_each_interaction() {
    let f = Fixture::new();
    let mut h = f.open();
    assert_eq!(install(&mut h, SHELF)["status"][RECENT], "片段 0");
    let initial = json!({"op":"renderView", "command": OPEN});
    let page = send(&mut h, initial.clone()).unwrap();
    assert!(run(&mut h, OPEN, None).is_err());
    assert!(run(&mut h, INSERT, None).is_err());
    assert!(send(&mut h, json!({"op":"renderView", "command": RECENT})).is_err());
    assert_eq!(
        run(&mut h, "sample.snippet-shelf.save", Some("A")).unwrap(),
        "已收藏到片段架"
    );
    let add = json!({"op":"renderView","command":OPEN,"token":page["token"],"action":"add","values":{"query":"","content":"B"}});
    for (field, value) in [
        ("action", json!("remove-1")),
        ("token", json!("stale")),
        ("values", json!({"query":""})),
        ("values", json!({"query":"","content":"hi","extra":"!"})),
    ] {
        let mut invalid = add.clone();
        invalid[field] = value;
        assert!(send(&mut h, invalid).is_err());
    }
    let next = send(&mut h, add.clone()).unwrap();
    assert!(send(&mut h, add).is_err());
    assert_eq!(
        next["controls"][2]["controls"][0]["controls"][0]["text"],
        "B"
    );
    assert_eq!(h.handle(Request::List).unwrap()["status"][RECENT], "片段 2");
    let remove = json!({"op":"renderView","command":OPEN,"token":next["token"],"action":"remove-1","values":{"query":"","content":""}});
    let last = send(&mut h, remove).unwrap();
    assert_eq!(run(&mut h, RECENT, None).unwrap(), "B");
    let replay = json!({"op":"renderView","command":OPEN,"token":last["token"],"action":"remove-2","values":{"query":"","content":""}});
    let id = "sample.snippet-shelf";
    send(&mut h, json!({"op":"reload","id":id})).unwrap();
    assert!(send(&mut h, replay).is_err());
    assert_eq!(run(&mut h, RECENT, None).unwrap(), "B");
    let disabled = send(&mut h, json!({"op":"toggle","id":id,"enabled":false})).unwrap();
    assert_eq!(disabled["status"], json!({}));
    assert!(send(&mut h, initial).is_err());
}

#[test]
fn composer_proposes_changes_only_after_explicit_selection() {
    let f = Fixture::new();
    let mut h = f.open();
    install(&mut h, SHELF);
    run(&mut h, "sample.snippet-shelf.save", Some("你好")).unwrap();
    let edit = send(&mut h, json!({"op":"run","command":INSERT,"input":"草稿"})).unwrap();
    assert_eq!(edit["approval"]["kind"], "view");
    assert!(send(&mut h, json!({"op":"renderView","command":OPEN})).is_err());
    let result = send(
        &mut h,
        json!({"op":"submitView","id":edit["id"],"token":edit["approval"]["token"],
        "action":"preview","values":{"snippet":"1. 你好"}}),
    )
    .unwrap();
    assert_eq!(result["panel"]["draft"], true);
    assert_eq!(result["panel"]["text"], "草稿\n你好");
    for permission in ["chat.readDraft", "window.webview"] {
        let mut pkg: Value = serde_json::from_str(SHELF).unwrap();
        pkg["manifest"]["permissions"]
            .as_array_mut()
            .unwrap()
            .retain(|p| p != permission);
        assert!(send(&mut h, json!({"op":"preview","raw":pkg.to_string()})).is_err());
    }
    for idx in [0, 2] {
        let mut pkg: Value = serde_json::from_str(SHELF).unwrap();
        pkg["manifest"]["contributes"]["commands"][idx]["exportTo"] = json!(["another.extension"]);
        assert!(send(&mut h, json!({"op":"preview","raw":pkg.to_string()})).is_err());
    }
}

#[test]
fn page_layout_and_status_updates_cannot_escape_the_extension() {
    let f = Fixture::new();
    let mut h = f.open();
    for bad in [
        json!({"type":"element","tag":"script","controls":[{"type":"text","text":"x"}]}),
        json!({"type":"element","tag":"div","style":{"position":"fixed"},"controls":[{"type":"text","text":"x"}]}),
        json!({"type":"element","tag":"div","style":{"color":"url(foo)"},"controls":[{"type":"text","text":"x"}]}),
        json!({"type":"command","command":"other.sample.run","label":"Go"}),
        json!({"type":"command","command":INSERT,"label":"Go"}),
    ] {
        let mut pkg: Value = serde_json::from_str(SHELF).unwrap();
        pkg["manifest"]["contributes"]["commands"]
            .as_array_mut()
            .unwrap()
            .truncate(1);
        pkg["code"] = json!(format!("exports.activate = () => require('diehao').window.registerView('{OPEN}', () => [{bad}]);"));
        install(&mut h, &pkg.to_string());
        assert!(send(&mut h, json!({"op":"renderView","command":OPEN})).is_err());
    }
    let mut pkg: Value = serde_json::from_str(SHELF).unwrap();
    pkg["code"] = json!(pkg["code"].as_str().unwrap().replace(
        "setStatusBarText(recent,",
        "setStatusBarText('other.sample.status',"
    ));
    let snap = install(&mut h, &pkg.to_string());
    assert_eq!(snap["status"], json!({}));
    assert!(snap["items"][0]["error"]
        .as_str()
        .unwrap()
        .contains("状态项"));
}

#[test]
fn refresh_requests_are_scoped_and_cannot_cause_render_loops() {
    let f = Fixture::new();
    let mut h = f.open();
    install(&mut h, SHELF);
    let open = json!({"op":"renderView","command":OPEN});
    send(&mut h, open.clone()).unwrap();
    run(&mut h, "sample.snippet-shelf.order", None).unwrap();
    assert_eq!(h.refresh.iter().collect::<Vec<_>>(), vec![OPEN]);
    for (id, from_view) in [("other.extension.page", false), (OPEN, true)] {
        let mut pkg: Value = serde_json::from_str(SHELF).unwrap();
        pkg["manifest"]["contributes"]["commands"]
            .as_array_mut()
            .unwrap()
            .truncate(1);
        pkg["manifest"]["permissions"] = json!(["window.webview", "chat.readSentMessages"]);
        pkg["manifest"]["activationEvents"] = json!(["onDidSendMessage"]);
        pkg["code"] = json!(format!(
            r#"
            const dh = require("diehao");
            exports.activate = () => {{
              dh.chat.onDidSendMessage(() => dh.window.refreshView("{id}"));
              dh.window.registerView("{OPEN}", () => {{
                if ({from_view}) dh.window.refreshView("{OPEN}");
                return [{{type:"text",text:"ok"}}];
              }});
            }};
        "#
        ));
        install(&mut h, &pkg.to_string());
        assert_eq!(send(&mut h, open.clone()).is_err(), from_view);
        if !from_view {
            h.event(
                Event::OnDidSendMessage,
                json!({"scope":"group","text":"hello"}),
            );
        }
        assert!(h.refresh.is_empty());
        assert!(h.handle(Request::List).unwrap()["items"][0]["error"].is_string());
    }
}
