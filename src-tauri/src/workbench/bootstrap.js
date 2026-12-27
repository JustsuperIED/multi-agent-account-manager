// Runs inside a dedicated QuickJS context. All output is untrusted and validated in Rust.
globalThis.__dispatchExtension = (function createHost(load) {
  "use strict";
  const commands = new Map();
  const listeners = new Map();
  const subscriptions = [];
  let manifest, settings, data, providers, output;
  const extension = { exports: {} };

  function subscribe(dispose) {
    let live = true;
    const handle = { dispose() { if (live) { live = false; dispose(); } } };
    subscriptions.push(handle);
    return handle;
  }

  function listen(name, callback) {
    if (!manifest.activationEvents.includes(name)) throw Error("未声明事件 " + name);
    if (typeof callback !== "function") throw Error("需要事件回调");
    if (!listeners.has(name)) listeners.set(name, new Set());
    const set = listeners.get(name);
    set.add(callback);
    return subscribe(() => set.delete(callback));
  }

  function register(id, callback, tool) {
    if (!manifest.contributes.commands.some(c => c.command === id && (c.menu === "tool") === tool))
      throw Error("未声明命令或类型不匹配 " + id);
    if (commands.has(id) || typeof callback !== "function") throw Error("命令重复或回调无效 " + id);
    commands.set(id, callback);
    return subscribe(() => commands.delete(id));
  }

  async function execute(id, args) {
    const handler = commands.get(id);
    if (!handler) throw Error("找不到命令 " + id);
    return await handler(args);
  }

  function check(permission) {
    if (!manifest.permissions.includes(permission)) throw Error("缺少权限 " + permission);
  }

  // Suspend only the current interactive command. Rust keeps the continuation
  // token outside this context and verifies each request independently.
  let wake, resume, running;
  function request(rpc) {
    if (!wake || resume) throw Error("只能在交互命令中依次等待宿主请求");
    const answer = new Promise((resolve, reject) => { resume = { resolve, reject }; });
    wake({ rpc });
    wake = undefined;
    return answer;
  }
  function invoke({ prompt }) {
    check("agents.invoke");
    return request({ kind: "agent", prompt });
  }
  function executeCommand(command, args) {
    if (commands.has(command)) return execute(command, args);
    check("commands.call");
    if (!manifest.imports.includes(command)) throw Error("未声明跨扩展命令 " + command);
    return request({ kind: "command", command, args });
  }

  const api = {
    commands: { registerCommand: (id, cb) => register(id, cb, false), executeCommand },
    tools: { registerTool: (id, cb) => register(id, cb, true), executeTool: execute },
    agents: { invoke, listProviders() { check("agents.listProviders"); return providers; } },
    chat: {
      onDidSendMessage: cb => listen("onDidSendMessage", cb),
      onDidReceiveMessage: cb => listen("onDidReceiveMessage", cb)
    },
    accounts: { onDidChangeActiveAccount: cb => listen("onDidChangeActiveAccount", cb) },
    configuration: { get: key => settings[key] },
    window: {
      showInformationMessage(text) { output = { text: String(text) }; },
      showWebviewPanel({ title, controls }) {
        check("window.webview");
        return request({ kind: "view", title, controls });
      },
      showPanel(title, text) { output = { title: String(title), text: String(text) }; }
    }
  };
  const storage = {
    get(key, fallback) { check("storage"); return data.has(key) ? data.get(key) : fallback; },
    update(key, value) {
      check("storage");
      if (value === undefined) data.delete(key);
      else data.set(key, value);
    }
  };

  return async function dispatch(input) {
    output = null;
    if (input.op === "activate") {
      manifest = input.manifest;
      settings = Object.assign(Object.create(null), input.settings);
      data = new Map(Object.entries(input.storage));
      providers = input.providers;
      load(name => {
        if (name !== "diehao") throw Error("只支持内置模块 diehao");
        return api;
      }, extension, extension.exports);
      await extension.exports.activate({ extensionId: manifest.id, storage, subscriptions });
      for (const c of manifest.contributes.commands) {
        if (!commands.has(c.command)) throw Error("未注册命令 " + c.command);
      }
    } else if (input.op === "deactivate") {
      try { await extension.exports.deactivate?.(); }
      finally {
        for (const item of subscriptions.splice(0).reverse()) {
          try { item.dispose(); } catch { /* Continue releasing other resources. */ }
        }
        commands.clear();
        listeners.clear();
      }
    } else if (input.op === "event") {
      for (const cb of [...(listeners.get(input.event) || [])]) await cb(input.payload);
    } else if (input.op === "export") {
      const reply = await execute(input.command, input.args);
      return { storage: Object.fromEntries(data), reply: reply ?? null };
    } else if (input.op === "run" || input.op === "resume") {
      const pause = new Promise(resolve => { wake = resolve; });
      if (input.op === "run") {
        running = execute(input.command, input.args);
      } else {
        const previous = resume;
        resume = undefined;
        if (input.error) previous.reject(Error(input.error));
        else previous.resolve(input.value);
      }
      const next = await Promise.race([pause, running.then(value => ({ value }))]);
      wake = undefined;
      if (next.rpc) return { storage: Object.fromEntries(data), rpc: next.rpc };
      running = undefined;
      const result = next.value;
      if (!output && result != null)
        api.window.showInformationMessage(typeof result === "string" ? result : JSON.stringify(result));
    }
    return { storage: Object.fromEntries(data), output };
  };
})
