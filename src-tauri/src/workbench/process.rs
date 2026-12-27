//! One desktop child per active extension. The child only hosts QuickJS.
//! Installation, permission checks, persistent state and Agent I/O stay in the manager.
use crate::agent_plugins::sandbox::{compile_or_get_bytecode, SandboxRuntime};
use serde::{de::DeserializeOwned, Deserialize, Serialize};
use serde_json::Value;
use std::{
    io::{Read, Write},
    process::{Child, Command, Stdio},
    sync::mpsc::{channel, sync_channel, Sender, SyncSender},
    time::Duration,
};

const FLAG: &str = "--diehao-extension-host";
const MAX_FRAME: usize = 2 * 1024 * 1024;
const TIMEOUT: Duration = Duration::from_secs(8);

#[derive(Serialize, Deserialize)]
enum Message {
    Check(String),
    Start(String),
    Dispatch(Value),
}
type Reply = Result<Value, String>;

fn read<T: DeserializeOwned>(input: &mut impl Read) -> Result<T, String> {
    let mut header = [0; 4];
    input
        .read_exact(&mut header)
        .map_err(|_| "扩展子进程连接已断开")?;
    let len = u32::from_be_bytes(header) as usize;
    if len > MAX_FRAME {
        return Err("扩展通信数据过大".into());
    }
    let mut buf = vec![0; len];
    input
        .read_exact(&mut buf)
        .map_err(|_| "扩展通信数据不完整")?;
    serde_json::from_slice(&buf).map_err(|_| "扩展通信数据无效".into())
}

fn write(output: &mut impl Write, message: &impl Serialize) -> Result<(), String> {
    let bytes = serde_json::to_vec(message).map_err(|e| e.to_string())?;
    if bytes.len() > MAX_FRAME {
        return Err("扩展通信数据过大".into());
    }
    output
        .write_all(&(bytes.len() as u32).to_be_bytes())
        .and_then(|_| output.write_all(&bytes))
        .and_then(|_| output.flush())
        .map_err(|_| "无法写入扩展子进程".into())
}

// Called before Tauri or its single-instance plugin starts.
pub(crate) fn run_child() -> bool {
    if !std::env::args_os().skip(1).eq([FLAG]) {
        return false;
    }
    let mut input = std::io::stdin().lock();
    let mut output = std::io::stdout().lock();
    let mut runtime = None;
    while let Ok(message) = read::<Message>(&mut input) {
        let reply = match (&runtime, message) {
            (None, Message::Check(script)) => compile_or_get_bytecode(&script).map(|_| Value::Null),
            (None, Message::Start(script)) => SandboxRuntime::new(&script).map(|vm| {
                runtime = Some(vm);
                Value::Null
            }),
            (Some(vm), Message::Dispatch(args)) => vm.dispatch_extension(args),
            _ => break,
        };
        if write(&mut output, &reply).is_err() || reply.is_err() || runtime.is_none() {
            break;
        }
    }
    true
}

pub(super) struct ExtensionRuntime {
    child: Child,
    tx: SyncSender<(Message, Sender<Reply>)>,
}

impl ExtensionRuntime {
    fn spawn() -> Result<Self, String> {
        let exe = std::env::current_exe().map_err(|e| e.to_string())?;
        let mut cmd = Command::new(exe);
        cmd.arg(FLAG)
            .env_clear()
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        // AppImage needs its bundled libraries. Do not forward account or API environment variables.
        for key in ["SystemRoot", "LD_LIBRARY_PATH", "DYLD_LIBRARY_PATH"] {
            if let Some(value) = std::env::var_os(key) {
                cmd.env(key, value);
            }
        }
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            cmd.creation_flags(0x08000000); // CREATE_NO_WINDOW
        }
        let child = cmd
            .spawn()
            .map_err(|e| format!("启动扩展子进程失败：{e}"))?;
        let (tx, rx) = sync_channel::<(Message, Sender<Reply>)>(1);
        let mut vm = Self { child, tx };
        let mut input = vm.child.stdin.take().ok_or("无法打开扩展输入")?;
        let mut output = vm.child.stdout.take().ok_or("无法打开扩展输出")?;
        // Time-bound *both* pipe operations, even if a child hangs before reading.
        std::thread::Builder::new()
            .name("extension-pipe".into())
            .spawn(move || {
                while let Ok((message, reply)) = rx.recv() {
                    let response = write(&mut input, &message)
                        .and_then(|_| read::<Reply>(&mut output))
                        .and_then(|r| r);
                    let failed = response.is_err();
                    if reply.send(response).is_err() || failed {
                        break;
                    }
                }
            })
            .map_err(|e| e.to_string())?;
        Ok(vm)
    }

    fn request(&self, message: Message) -> Reply {
        let (tx, rx) = channel();
        self.tx
            .try_send((message, tx))
            .map_err(|_| "扩展子进程不可用")?;
        rx.recv_timeout(TIMEOUT).map_err(|_| "扩展子进程无响应")?
    }

    pub(super) fn new(script: &str) -> Result<Self, String> {
        let vm = Self::spawn()?;
        vm.request(Message::Start(script.into()))?;
        Ok(vm)
    }

    pub(super) fn dispatch_extension(&self, args: Value) -> Reply {
        self.request(Message::Dispatch(args))
    }
}

pub(super) fn preflight(script: &str) -> Result<(), String> {
    ExtensionRuntime::spawn()?
        .request(Message::Check(script.into()))
        .map(|_| ())
}

impl Drop for ExtensionRuntime {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}
