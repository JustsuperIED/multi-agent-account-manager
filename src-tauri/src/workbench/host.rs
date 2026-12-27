use super::manifest::*;
use crate::agent_plugins::sandbox::SandboxRuntime;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{collections::BTreeMap, fs, path::PathBuf};

const MAX_INSTALLED: usize = 32;
const MAX_ACTIVE: usize = 8;

#[derive(Serialize, Deserialize, Clone)]
struct Installed {
    package: Package,
    digest: String,
    enabled: bool,
    settings: Data,
    storage: Data,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Panel {
    title: Option<String>,
    text: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Outcome {
    storage: Data,
    output: Option<Panel>,
    prompt: Option<String>,
}

struct Pending {
    token: String,
    prompt: Option<String>,
    since: std::time::Instant,
}

#[derive(Deserialize)]
#[serde(tag = "op", rename_all = "camelCase", deny_unknown_fields)]
pub enum Request {
    Start,
    List,
    Preview {
        raw: String,
    },
    Install {
        raw: String,
        digest: String,
    },
    Toggle {
        id: String,
        enabled: bool,
    },
    Reload {
        id: String,
    },
    Uninstall {
        id: String,
    },
    Configure {
        id: String,
        settings: Data,
    },
    Run {
        command: String,
        #[serde(default)]
        message: Option<String>,
        #[serde(default)]
        input: Option<String>,
    },
    Approve {
        id: String,
        token: String,
        provider: String,
        uuid: String,
    },
    Cancel {
        id: String,
        token: String,
    },
    // These messages are private to the trusted Tauri handler.
    #[serde(skip)]
    Take {
        id: String,
        token: String,
    },
    #[serde(skip)]
    Resume {
        id: String,
        token: String,
        text: String,
    },
    AccountChanged {
        provider: Option<String>,
    },
}

pub struct Host {
    dir: PathBuf,
    installed: BTreeMap<String, Installed>,
    active: BTreeMap<String, SandboxRuntime>,
    errors: BTreeMap<String, String>,
    last_event: BTreeMap<String, Panel>,
    pending: BTreeMap<String, Pending>,
    started: bool,
}

impl Host {
    pub fn open(dir: PathBuf) -> Result<Self, String> {
        fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        let mut installed = BTreeMap::new();
        for item in fs::read_dir(&dir).map_err(|e| e.to_string())? {
            let path = item.map_err(|e| e.to_string())?.path();
            if path.extension().is_none_or(|ext| ext != "json") {
                continue;
            }
            let read = || -> Option<Installed> {
                if path.symlink_metadata().ok()?.is_symlink()
                    || path.metadata().ok()?.len() > 512 * 1024
                {
                    return None;
                }
                let record: Installed = serde_json::from_slice(&fs::read(&path).ok()?).ok()?;
                let m = &record.package.manifest;
                m.validate().ok()?;
                m.settings(&record.settings).ok()?;
                if path != dir.join(format!("{}.json", m.id)) {
                    return None;
                }
                Some(record)
            };
            if let Some(record) = read() {
                installed.insert(record.package.manifest.id.clone(), record);
            } else {
                eprintln!("无法加载扩展记录 {:?}", path.file_name());
            }
        }
        Ok(Self {
            dir,
            installed,
            active: BTreeMap::new(),
            errors: BTreeMap::new(),
            last_event: BTreeMap::new(),
            pending: BTreeMap::new(),
            started: false,
        })
    }

    fn save(&mut self, record: Installed) -> Result<(), String> {
        let id = record.package.manifest.id.clone();
        let bytes = serde_json::to_vec(&record).map_err(|e| e.to_string())?;
        if bytes.len() > 512 * 1024 {
            return Err("扩展记录过大".into());
        }
        crate::agent_plugins::write_bytes_atomic(&self.dir.join(format!("{id}.json")), &bytes)?;
        self.installed.insert(id, record);
        Ok(())
    }

    fn get(&self, id: &str) -> Result<&Installed, String> {
        self.installed
            .get(id)
            .ok_or_else(|| "扩展未安装".to_string())
    }

    fn check_bindings(&self, manifest: &Manifest) -> Result<(), String> {
        for record in self
            .installed
            .values()
            .filter(|r| r.enabled && r.package.manifest.id != manifest.id)
        {
            for cmd in &record.package.manifest.contributes.commands {
                if cmd.keybinding.is_some()
                    && manifest
                        .contributes
                        .commands
                        .iter()
                        .any(|c| c.keybinding == cmd.keybinding)
                {
                    return Err(format!("快捷键已由 {} 占用", record.package.manifest.name));
                }
            }
        }
        Ok(())
    }

    fn call(&mut self, id: &str, args: Value) -> Result<Option<Panel>, String> {
        let interactive = args["op"] == "run";
        let result = self
            .active
            .get(id)
            .ok_or("扩展未激活")?
            .dispatch_extension(args)?;
        let out: Outcome =
            serde_json::from_value(result).map_err(|e| format!("扩展输出无效：{e}"))?;
        let record = self.get(id)?;
        if out.storage != record.storage {
            if !record
                .package
                .manifest
                .permissions
                .contains(&Permission::Storage)
            {
                return Err("未授权扩展存储".into());
            }
            if out.storage.len() > 256
                || out.storage.keys().any(|k| k.is_empty() || k.len() > 128)
                || serde_json::to_vec(&out.storage)
                    .map_err(|e| e.to_string())?
                    .len()
                    > 64 * 1024
            {
                return Err("扩展存储超过配额".into());
            }
            let mut updated = record.clone();
            updated.storage = out.storage;
            self.save(updated)?;
        }
        if let Some(prompt) = out.prompt {
            if !interactive
                || !self
                    .get(id)?
                    .package
                    .manifest
                    .permissions
                    .contains(&Permission::Invoke)
            {
                return Err("只有获授权的交互命令可以请求 Agent".into());
            }
            if prompt.trim().is_empty() || prompt.len() > 64 * 1024 {
                return Err("Agent 提示词为空或超过 64 KiB".into());
            }
            self.pending.insert(
                id.to_owned(),
                Pending {
                    token: uuid::Uuid::new_v4().to_string(),
                    prompt: Some(prompt),
                    since: std::time::Instant::now(),
                },
            );
        }
        Ok(out.output)
    }

    fn activate(&mut self, id: &str) -> Result<Option<Panel>, String> {
        let record = self.get(id)?;
        if !record.enabled {
            return Err("扩展已停用".into());
        }
        if self.active.contains_key(id) {
            return Ok(None);
        }
        if self.active.len() >= MAX_ACTIVE {
            return Err("已达 8 个常驻扩展上限，请先停用其他扩展".into());
        }
        let manifest = &record.package.manifest;
        let providers = if manifest.permissions.contains(&Permission::Providers) {
            super::provider_list()
        } else {
            Vec::new()
        };
        let args = json!({"op":"activate", "manifest":manifest, "settings":manifest.settings(&record.settings)?,
            "storage":record.storage, "providers":providers});
        let vm = SandboxRuntime::new(&record.package.script())?;
        self.active.insert(id.to_owned(), vm);
        self.call(id, args)
    }

    fn stop(&mut self, id: &str) {
        self.last_event.remove(id);
        self.pending.remove(id);
        if self.active.contains_key(id) {
            // Release the entire context even when deactivate or a disposer fails.
            let _ = self.call(id, json!({"op":"deactivate"}));
            self.active.remove(id);
        }
        self.errors.remove(id);
    }

    fn report(
        &mut self,
        id: &str,
        result: Result<Option<Panel>, String>,
    ) -> Result<Option<Panel>, String> {
        if let Err(err) = &result {
            self.active.remove(id);
            self.errors
                .insert(id.to_owned(), err.chars().take(512).collect());
        } else {
            self.errors.remove(id);
        }
        result
    }

    pub fn event(&mut self, event: Event, payload: Value) {
        let ids: Vec<_> = self
            .installed
            .iter()
            .filter(|(id, r)| {
                r.enabled
                    && !self.pending.contains_key(*id)
                    && !self.errors.contains_key(*id)
                    && r.package.manifest.activation_events.contains(&event)
            })
            .map(|(id, _)| id.clone())
            .collect();
        for id in ids {
            let result = self.activate(&id).and_then(|welcome| {
                if event == Event::OnStartupFinished {
                    return Ok(welcome);
                }
                self.call(&id, json!({"op":"event","event":event,"payload":payload}))
                    .map(|panel| panel.or(welcome))
            });
            if let Ok(Some(panel)) = self.report(&id, result) {
                self.last_event.insert(id, panel);
            }
        }
    }

    fn run(
        &mut self,
        command: String,
        message: Option<String>,
        input: Option<String>,
    ) -> Result<Value, String> {
        let id = command.rsplit_once('.').ok_or("命令格式错误")?.0.to_owned();
        if self.pending.contains_key(&id) {
            return Err("该扩展有未完成的请求，请先重新加载扩展".into());
        }
        let m = &self.get(&id)?.package.manifest;
        let cmd = m
            .contributes
            .commands
            .iter()
            .find(|c| c.command == command)
            .ok_or("未声明该命令")?;
        let args = if cmd.menu == Menu::ChatMessage {
            if !m.permissions.contains(&Permission::Selected) {
                return Err("没有所选消息读取权限".into());
            }
            let text = message.ok_or("需要先选择消息")?;
            if text.len() > 256 * 1024 {
                return Err("所选消息超过 256 KiB".into());
            }
            json!({"text":text})
        } else {
            if message.is_some() {
                return Err("只有消息菜单可以读取消息".into());
            }
            let text = input.unwrap_or_default();
            if text.len() > 8192 {
                return Err("命令输入超过 8 KiB".into());
            }
            json!({"input":text})
        };
        let result = self.activate(&id).and_then(|welcome| {
            self.call(&id, json!({"op":"run","command":command,"args":args}))
                .map(|panel| panel.or(welcome))
        });
        let panel = self.report(&id, result)?;
        let approval = self
            .pending
            .get(&id)
            .map(|p| json!({"token":p.token,"prompt":p.prompt}));
        Ok(json!({"id":id,"panel":panel,"approval":approval}))
    }

    pub fn handle(&mut self, request: Request) -> Result<Value, String> {
        let expired: Vec<_> = self
            .pending
            .iter()
            .filter(|(_, p)| p.since.elapsed().as_secs() > 300)
            .map(|(id, _)| id.clone())
            .collect();
        for id in expired {
            self.stop(&id);
        }
        match request {
            Request::Start if !self.started => {
                self.started = true;
                self.event(Event::OnStartupFinished, Value::Null);
            }
            Request::Start | Request::List => (),
            Request::Preview { raw } => {
                let (pkg, digest) = Package::parse(&raw)?;
                return Ok(json!({"manifest":pkg.manifest,"digest":digest}));
            }
            Request::Install { raw, digest } => {
                let (pkg, actual) = Package::parse(&raw)?;
                if digest != actual {
                    return Err("扩展包已变化，请重新确认权限".into());
                }
                let id = pkg.manifest.id.clone();
                if self.installed.len() >= MAX_INSTALLED && !self.installed.contains_key(&id) {
                    return Err("最多安装 32 个扩展".into());
                }
                self.check_bindings(&pkg.manifest)?;
                // A local package has no publisher identity. Do not silently pass old data to new code.
                let record = Installed {
                    package: pkg,
                    digest,
                    enabled: true,
                    settings: Data::new(),
                    storage: Data::new(),
                };
                self.stop(&id);
                self.save(record)?;
                self.start_if_requested(&id);
            }
            Request::Toggle { id, enabled } => {
                if enabled {
                    self.check_bindings(&self.get(&id)?.package.manifest)?;
                }
                self.stop(&id);
                let mut record = self.get(&id)?.clone();
                record.enabled = enabled;
                self.save(record)?;
                self.start_if_requested(&id);
            }
            Request::Configure { id, settings } => {
                let settings = self.get(&id)?.package.manifest.settings(&settings)?;
                self.stop(&id);
                let mut record = self.get(&id)?.clone();
                record.settings = settings;
                self.save(record)?;
                self.start_if_requested(&id);
            }
            Request::Reload { id } => {
                self.stop(&id);
                let result = self.activate(&id);
                if let Ok(Some(panel)) = self.report(&id, result) {
                    self.last_event.insert(id, panel);
                }
            }
            Request::Uninstall { id } => {
                self.get(&id)?;
                self.stop(&id);
                fs::remove_file(self.dir.join(format!("{id}.json"))).map_err(|e| e.to_string())?;
                self.installed.remove(&id);
            }
            Request::Run {
                command,
                message,
                input,
            } => return self.run(command, message, input),
            Request::Approve { .. } => return Err("需要由管理页面确认".into()),
            Request::Take { id, token } => {
                let pending = self
                    .pending
                    .get_mut(&id)
                    .filter(|p| p.token == token)
                    .ok_or("请求已过期")?;
                let prompt = pending.prompt.take().ok_or("请求已处理")?;
                pending.since = std::time::Instant::now();
                return Ok(Value::String(prompt));
            }
            Request::Cancel { id, token } => {
                if self.pending.get(&id).is_some_and(|p| p.token == token) {
                    self.stop(&id);
                }
                return Ok(Value::Null);
            }
            Request::Resume { id, token, text } => {
                if !self
                    .pending
                    .get(&id)
                    .is_some_and(|p| p.token == token && p.prompt.is_none())
                {
                    return Err("请求已取消或过期".into());
                }
                self.pending.remove(&id);
                if text.len() > 256 * 1024 {
                    self.stop(&id);
                    return Err("Agent 回复超过 256 KiB".into());
                }
                let result = self.call(&id, json!({"op":"resume","text":text}));
                return Ok(json!({"id":id,"panel":self.report(&id,result)?}));
            }
            Request::AccountChanged { provider } => {
                self.event(
                    Event::OnDidChangeActiveAccount,
                    json!({"providerId":provider}),
                );
                return Ok(Value::Null);
            }
        }
        let items: Vec<_> = self
            .installed
            .iter()
            .map(|(id, r)| {
                json!({
                    "manifest":r.package.manifest, "digest":r.digest, "enabled":r.enabled,
                    "active":self.active.contains_key(id), "error":self.errors.get(id),
                    "lastEvent":self.last_event.get(id),
                    "settings":r.package.manifest.settings(&r.settings).unwrap_or_default()
                })
            })
            .collect();
        Ok(json!({"items":items}))
    }

    fn start_if_requested(&mut self, id: &str) {
        if self.installed.get(id).is_some_and(|r| {
            r.enabled
                && r.package
                    .manifest
                    .activation_events
                    .contains(&Event::OnStartupFinished)
        }) {
            let result = self.activate(id);
            if let Ok(Some(panel)) = self.report(id, result) {
                self.last_event.insert(id.to_string(), panel);
            }
        }
    }
}

impl Drop for Host {
    fn drop(&mut self) {
        for id in self.active.keys().cloned().collect::<Vec<_>>() {
            self.stop(&id);
        }
    }
}
