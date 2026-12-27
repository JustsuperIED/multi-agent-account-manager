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
    let disabled = Workbench::new(f.0.clone(), false);
    assert!(disabled.request(Request::List).await.is_err());
    let worker = Workbench::new(f.0.clone(), true);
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
