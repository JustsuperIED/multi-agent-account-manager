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

  // A command can suspend for one user-confirmed Agent turn. Other extensions
  // keep running on the worker while the host waits for consent and the network.
  let wake, resume, running;
  function invoke({ prompt }) {
    check("agents.invoke");
    if (!wake || resume || typeof prompt !== "string") throw Error("每条交互命令只可请求一次 Agent");
    const answer = new Promise(resolve => { resume = resolve; });
    wake({ prompt });
    wake = undefined;
    return answer;
  }

  const api = {
    commands: { registerCommand: (id, cb) => register(id, cb, false), executeCommand: execute },
    tools: { registerTool: (id, cb) => register(id, cb, true), executeTool: execute },
    agents: { invoke, listProviders() { check("agents.listProviders"); return providers; } },
    chat: { onDidSendMessage: cb => listen("onDidSendMessage", cb) },
    accounts: { onDidChangeActiveAccount: cb => listen("onDidChangeActiveAccount", cb) },
    configuration: { get: key => settings[key] },
    window: {
      showInformationMessage(text) { output = { text: String(text) }; },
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
    } else if (input.op === "run" || input.op === "resume") {
      let result;
      if (input.op === "run") {
        const pause = new Promise(resolve => { wake = resolve; });
        running = execute(input.command, input.args);
        const next = await Promise.race([pause, running.then(value => ({ value }))]);
        wake = undefined;
        if (next.prompt !== undefined)
          return { storage: Object.fromEntries(data), prompt: next.prompt };
        result = next.value;
      } else {
        resume({ text: input.text });
        resume = undefined;
        result = await running;
      }
      running = undefined;
      if (!output && result != null)
        api.window.showInformationMessage(typeof result === "string" ? result : JSON.stringify(result));
    }
    return { storage: Object.fromEntries(data), output };
  };
})
