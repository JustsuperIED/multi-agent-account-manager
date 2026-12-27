//! Process and data boundary between the account manager and Code OSS.
//! No account store, manager IPC, service credentials or arbitrary commands are
//! exposed through this protocol. Node extensions still run with local user rights.
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File, OpenOptions},
    io::{BufRead, BufReader, Read, Write},
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    sync::mpsc,
    thread,
    time::{Duration, Instant},
};
use uuid::Uuid;

pub const VERSION: &str = "1.143.17232";
pub const MAX_ARCHIVE: u64 = 120 * 1024 * 1024;
const MAX_MESSAGE: usize = 256 * 1024;
const NODE: &str = if cfg!(windows) { "node.exe" } else { "node" };

pub fn asset() -> Result<(String, &'static str), String> {
    let (platform, sha) = match (std::env::consts::OS, std::env::consts::ARCH) {
        ("linux", "x86_64") => (
            "linux-x64",
            "0d1e00fa4e3564617aba798a88395d9a5fb507d771d711e0454bb1065a030f7c",
        ),
        ("linux", "aarch64") => (
            "linux-arm64",
            "5ad0ccbda2010e99dbb8306fbabfcfd91c80a56ad579ad7903f6635b95d0615f",
        ),
        ("macos", "x86_64") => (
            "darwin-x64",
            "414a4d2ec2abd60d9a2704d0dd205c256e13ece2f162a3889b914e4a92fb2184",
        ),
        ("macos", "aarch64") => (
            "darwin-arm64",
            "2a33e8d5c39cad9a1f6c81a56c908367a60738f08ff72304ff42b62652c41b01",
        ),
        ("windows", "x86_64") => (
            "win32-x64",
            "391348e8fcecce9a6a14907d9663d5d0a67726abb2a001a71aaabe2616613489",
        ),
        _ => return Err("当前平台没有受支持的 Code OSS 桌面运行包".into()),
    };
    Ok((format!("https://github.com/VSCodium/vscodium/releases/download/{VERSION}/vscodium-reh-web-{platform}-{VERSION}.tar.gz"), sha))
}

fn err(e: impl std::fmt::Display) -> String {
    e.to_string()
}

fn private_dir(path: &Path) -> Result<(), String> {
    let mut builder = fs::DirBuilder::new();
    builder.recursive(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        builder.mode(0o700);
    }
    builder.create(path).map_err(err)
}

fn private_write(path: &Path, data: &[u8]) -> Result<(), String> {
    let mut opts = OpenOptions::new();
    opts.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.mode(0o600);
    }
    opts.open(path)
        .and_then(|mut f| f.write_all(data))
        .map_err(err)
}

fn runtime_valid(dir: &Path) -> bool {
    [
        NODE,
        "out/server-main.js",
        "product.json",
        "out/vs/code/browser/workbench/workbench.js",
    ]
    .iter()
    .all(|p| dir.join(p).is_file())
}

pub fn install(root: &Path, archive: Vec<u8>) -> Result<(), String> {
    let (_, sha) = asset()?;
    if archive.len() as u64 > MAX_ARCHIVE || format!("{:x}", Sha256::digest(&archive)) != sha {
        return Err("Code OSS 运行包校验失败，未解压或运行".into());
    }
    private_dir(root)?;
    let target = root.join(VERSION);
    if runtime_valid(&target) {
        return Ok(());
    }
    let staging = root.join(format!("unpack-{}", Uuid::new_v4()));
    let result = (|| {
        private_dir(&staging)?;
        let mut tar = tar::Archive::new(flate2::read::GzDecoder::new(&archive[..]));
        tar.unpack(&staging).map_err(err)?;
        if !runtime_valid(&staging) {
            return Err("运行包缺少 Node 或 Code OSS 工作台文件".into());
        }
        if target.exists() {
            fs::remove_dir_all(&target).map_err(err)?;
        }
        fs::rename(&staging, &target).map_err(err)
    })();
    if result.is_err() {
        let _ = fs::remove_dir_all(staging);
    }
    result
}

#[derive(Deserialize, Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Action {
    pub owner: String,
    pub command: String,
    pub title: String,
    pub menu: String,
}
impl Action {
    fn valid(&self) -> bool {
        !self.owner.is_empty()
            && self.owner.len() <= 160
            && self.title.chars().count() <= 80
            && !self.title.trim().is_empty()
            && !self.title.chars().any(char::is_control)
            && !self.command.is_empty()
            && self.command.len() <= 192
            && self
                .command
                .bytes()
                .chain(self.owner.bytes())
                .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
            && matches!(
                self.menu.as_str(),
                "chatMessage" | "sidebar" | "statusBar" | "commandPalette"
            )
    }
}

#[derive(Deserialize, Serialize)]
#[serde(tag = "kind", rename_all = "camelCase", deny_unknown_fields)]
pub enum Intent {
    Extensions {
        query: Option<String>,
    },
    Installed {},
    Debug {},
    Starter {},
    Message {
        text: String,
    },
    Command {
        owner: String,
        command: String,
        text: Option<String>,
    },
}

fn read_json(path: PathBuf) -> Option<Value> {
    let meta = path.symlink_metadata().ok()?;
    if !meta.is_file() || meta.len() > 2 * 1024 * 1024 {
        return None;
    }
    let mut data = vec![];
    File::open(path)
        .ok()?
        .take(2 * 1024 * 1024)
        .read_to_end(&mut data)
        .ok()?;
    serde_json::from_slice(&data).ok()
}

struct Session {
    child: Child,
    dir: PathBuf,
    port: u16,
    token: String,
}
impl Drop for Session {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
        let _ = fs::remove_dir_all(&self.dir);
    }
}

pub struct Runtime {
    pub root: PathBuf,
    session: Option<Session>,
    last_output: Option<Value>,
}
impl Runtime {
    pub fn new(root: PathBuf) -> Self {
        Self {
            root,
            session: None,
            last_output: None,
        }
    }
    pub fn stop(&mut self) {
        self.collect_output();
        self.session = None;
    }

    fn collect_output(&mut self) {
        if let Some(v) = self.bridge("result.json").filter(|v| {
            v["text"].as_str().is_some_and(|s| s.len() <= MAX_MESSAGE)
                && v["id"].as_str().is_some_and(|s| Uuid::parse_str(s).is_ok())
        }) {
            self.last_output = Some(json!({"text":v["text"],"id":v["id"]}));
        }
    }
    pub fn owns(&self, port: u16) -> bool {
        self.session.as_ref().is_some_and(|s| s.port == port)
    }
    pub fn ready(&self) -> bool {
        runtime_valid(&self.root.join(VERSION))
    }
    pub fn running(&mut self) -> bool {
        if let Some(s) = &mut self.session {
            if matches!(s.child.try_wait(), Ok(None)) {
                return true;
            }
            self.stop();
        }
        false
    }

    fn bridge(&self, name: &str) -> Option<Value> {
        read_json(self.session.as_ref()?.dir.join(name))
    }
    fn actions(&self) -> Vec<Action> {
        self.bridge("actions.json")
            .and_then(|j| serde_json::from_value::<Vec<Action>>(j).ok())
            .unwrap_or_default()
            .into_iter()
            .filter(Action::valid)
            .take(128)
            .collect()
    }
    pub fn status(&mut self) -> Result<Value, String> {
        let (url, sha) = asset()?;
        let running = self.running();
        self.collect_output();
        Ok(
            json!({"version":VERSION,"url":url,"sha":sha,"ready":self.ready(),"running":running,
            "actions":self.actions(),"output":self.last_output}),
        )
    }

    pub fn clear(&mut self, id: &str) -> Result<(), String> {
        if self.last_output.as_ref().is_some_and(|v| v["id"] == id) {
            self.last_output = None;
        }
        if let Some(s) = &self.session {
            if self.bridge("result.json").is_some_and(|v| v["id"] == id) {
                fs::remove_file(s.dir.join("result.json")).map_err(err)?;
            }
        }
        Ok(())
    }

    pub fn send(&self, intent: &Intent) -> Result<(), String> {
        let session = self.session.as_ref().ok_or("工作台尚未启动")?;
        let text = match intent {
            Intent::Extensions { query: Some(query) }
                if query.len() > 256 || query.chars().any(char::is_control) =>
            {
                return Err("扩展搜索内容无效或过长".into());
            }
            Intent::Message { text } => Some(text),
            Intent::Command {
                owner,
                command,
                text,
            } => {
                if !self.actions().iter().any(|a| {
                    &a.owner == owner
                        && &a.command == command
                        && (a.menu == "chatMessage") == text.is_some()
                }) {
                    return Err("此扩展命令未注册或已经停用".into());
                }
                text.as_ref()
            }
            _ => None,
        };
        if text.is_some_and(|s| s.trim().is_empty() || s.len() > MAX_MESSAGE) {
            return Err("消息为空或超过 256 KiB".into());
        }
        let dir = &session.dir;
        if fs::read_dir(dir).map_err(err)?.take(36).count() >= 36 {
            return Err("工作台等待处理的请求过多，请确认工作台已连接".into());
        }
        let id = Uuid::new_v4();
        let tmp = dir.join(format!("{id}.tmp"));
        private_write(&tmp, &serde_json::to_vec(intent).map_err(err)?)?;
        fs::rename(tmp, dir.join(format!("in-{id}.json"))).map_err(err)
    }

    fn base_command(&self, entry: &str) -> Command {
        let bin = self.root.join(VERSION);
        let mut cmd = Command::new(bin.join(NODE));
        cmd.current_dir(&bin)
            .arg(bin.join("out").join(entry))
            .arg("--server-data-dir")
            .arg(self.root.join("profile"))
            .arg("--telemetry-level")
            .arg("off")
            .stdin(Stdio::null())
            .env_clear();
        for name in [
            "HOME",
            "PATH",
            "LANG",
            "LC_ALL",
            "SHELL",
            "USER",
            "LOGNAME",
            "TMPDIR",
            "TERM",
            "DISPLAY",
            "XDG_RUNTIME_DIR",
            "SystemRoot",
            "WINDIR",
            "COMSPEC",
            "PATHEXT",
            "TEMP",
            "TMP",
            "USERPROFILE",
            "USERNAME",
            "APPDATA",
            "LOCALAPPDATA",
            "ProgramFiles",
            "ProgramData",
        ] {
            if let Some(v) = std::env::var_os(name) {
                cmd.env(name, v);
            }
        }
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            cmd.creation_flags(0x08000000);
        }
        cmd
    }

    // Installs into this workbench's private profile via the upstream VSIX
    // installer. Only a path returned by the native file chooser enters here.
    pub fn install_vsix(&mut self, path: &Path) -> Result<(), String> {
        if !self.ready()
            || !path.is_file()
            || !path
                .extension()
                .is_some_and(|e| e.eq_ignore_ascii_case("vsix"))
        {
            return Err("请选择本地 .vsix 扩展包".into());
        }
        if self.running() {
            return Err("请先关闭 Code 工作台再安装本地包".into());
        }
        let mut child = self
            .base_command("server-main.js")
            .arg("--install-extension")
            .arg(path)
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .map_err(err)?;
        let start = Instant::now();
        loop {
            match child.try_wait().map_err(err)? {
                Some(status) if status.success() => return Ok(()),
                Some(_) => return Err("VSIX 安装失败，请核对扩展版本、依赖和目标平台".into()),
                None if start.elapsed() > Duration::from_secs(120) => {
                    let _ = child.kill();
                    let _ = child.wait();
                    return Err("VSIX 安装超时".into());
                }
                None => thread::sleep(Duration::from_millis(100)),
            }
        }
    }

    pub fn sample(&mut self) -> Result<(), String> {
        let path = self.root.join(format!("{}.vsix", Uuid::new_v4()));
        private_write(
            &path,
            include_bytes!("../../../examples/code-text-lab.vsix"),
        )?;
        let result = self.install_vsix(&path);
        let _ = fs::remove_file(path);
        result
    }

    fn prepare(&self) -> Result<(), String> {
        // This pinned distribution embeds the public CDN in its web client.
        // Keep the original CLI untouched and configure a private server entry
        // with an isolated local frame origin for offline Webview support.
        let out = self.root.join(VERSION).join("out");
        let source = fs::read_to_string(out.join("server-main.js")).map_err(err)?;
        let main = configure_views(&source)?;
        crate::agent_plugins::write_bytes_atomic(
            &out.join("diehao-views.mjs"),
            include_bytes!("views.mjs"),
        )?;
        crate::agent_plugins::write_bytes_atomic(&out.join("diehao-main.mjs"), main.as_bytes())?;
        let bridge = self.root.join(VERSION).join("extensions/diehao-workbench");
        private_dir(&bridge)?;
        for (name, content) in [
            (
                "package.json",
                include_str!("../../../code-extension/package.json"),
            ),
            (
                "extension.js",
                include_str!("../../../code-extension/extension.js"),
            ),
            ("icon.svg", include_str!("../../../code-extension/icon.svg")),
        ] {
            crate::agent_plugins::write_bytes_atomic(&bridge.join(name), content.as_bytes())?;
        }
        let workspace = self.root.join("workspace");
        private_dir(&workspace)?;
        let project = workspace.join("code-text-lab");
        if !project.exists() {
            private_dir(&project.join(".vscode"))?;
            for (name, content) in [
                (
                    "package.json",
                    include_str!("../../../examples/code-text-lab/package.json"),
                ),
                (
                    "extension.js",
                    include_str!("../../../examples/code-text-lab/extension.js"),
                ),
                (
                    "LICENSE",
                    include_str!("../../../examples/code-text-lab/LICENSE"),
                ),
                (
                    "README.md",
                    include_str!("../../../examples/code-text-lab/README.md"),
                ),
                (
                    ".vscode/launch.json",
                    include_str!("../../../examples/code-text-lab/.vscode/launch.json"),
                ),
            ] {
                private_write(&project.join(name), content.as_bytes())?;
            }
        }
        Ok(())
    }

    pub fn start(&mut self) -> Result<(u16, String, PathBuf), String> {
        if !self.running() {
            if !self.ready() {
                return Err("请先安装 Code OSS 运行包".into());
            }
            self.prepare()?;
            let dir = self.root.join(format!("session-{}", Uuid::new_v4()));
            private_dir(&dir)?;
            let token = Uuid::new_v4().to_string();
            private_write(&dir.join("token"), token.as_bytes())?;
            let port = fs::read_to_string(self.root.join("editor-port"))
                .ok()
                .and_then(|s| s.parse::<u16>().ok())
                .filter(|port| *port >= 1024);
            // Reuse our browser origin for editor settings. The server itself
            // binds the port before we navigate, falling back if it is taken.
            let port_arg = port
                .map(|p| format!("{}-{}", p, p.saturating_add(32)))
                .unwrap_or_else(|| "0".into());
            let mut child = self
                .base_command("diehao-main.mjs")
                .stdin(Stdio::piped())
                .env("DIEHAO_BRIDGE_DIR", &dir)
                .arg("--host")
                .arg("127.0.0.1")
                .arg("--port")
                .arg(port_arg)
                .arg("--connection-token-file")
                .arg(dir.join("token"))
                .stdout(Stdio::piped())
                .stderr(Stdio::null())
                .spawn()
                .map_err(err)?;
            let output = child.stdout.take().ok_or("无法连接 Code 工作台")?;
            let mut session = Session {
                child,
                dir,
                port: 0,
                token,
            };
            let (tx, rx) = mpsc::channel();
            thread::Builder::new()
                .name("code-workbench-pipe".into())
                .spawn(move || {
                    let mut reader = BufReader::new(output);
                    // Never log the startup URL. It contains a one-session credential.
                    for line in reader
                        .by_ref()
                        .take(128 * 1024)
                        .lines()
                        .map_while(Result::ok)
                    {
                        if let Some(port) = line
                            .strip_prefix("Extension host agent listening on ")
                            .and_then(|s| s.trim().parse::<u16>().ok())
                        {
                            let _ = tx.send(port);
                            break;
                        }
                    }
                    drop(tx);
                    let _ = std::io::copy(&mut reader, &mut std::io::sink());
                })
                .map_err(err)?;
            session.port = rx
                .recv_timeout(Duration::from_secs(25))
                .map_err(|_| "Code 工作台未能启动，请检查运行包和系统权限")?;
            crate::agent_plugins::write_bytes_atomic(
                &self.root.join("editor-port"),
                session.port.to_string().as_bytes(),
            )?;
            self.session = Some(session);
        }
        let s = self.session.as_ref().ok_or("工作台未运行")?;
        Ok((
            s.port,
            s.token.clone(),
            self.root.join("workspace/code-text-lab"),
        ))
    }
}

fn configure_views(source: &str) -> Result<String, String> {
    const OPTIONS: &str = ",callbackRoute:";
    const CSP: &str = r#""frame-src 'self' https://*.vscode-cdn.net data:;""#;
    if source.matches(OPTIONS).count() != 1 || source.matches(CSP).count() != 1 {
        return Err("Code OSS 版本与本地 Webview 配置不匹配".into());
    }
    let body = source
        .replace(
            OPTIONS,
            ",webviewEndpoint:`http://{{uuid}}.diehao.localhost:${diehaoViewPort}/`,callbackRoute:",
        )
        .replace(
            CSP,
            "`frame-src 'self' http://*.diehao.localhost:${diehaoViewPort} data:;`",
        );
    Ok(format!(
        "import {{port as diehaoViewPort}} from './diehao-views.mjs';\n{body}"
    ))
}

pub fn editor_url(port: u16, token: &str, folder: &Path) -> Result<url::Url, String> {
    let folder = url::Url::from_directory_path(folder).map_err(|_| "无效工作区")?;
    let mut url = url::Url::parse(&format!("http://editor.diehao.localhost:{port}/"))
        .map_err(|_| "工作台地址无效")?;
    let path = folder
        .to_file_path()
        .map_err(|_| "工作区路径无效")?
        .to_string_lossy()
        .replace('\\', "/");
    let path = if cfg!(windows) {
        format!("/{path}")
    } else {
        path
    };
    url.query_pairs_mut()
        .append_pair("tkn", token)
        .append_pair("folder", &path);
    Ok(url)
}
