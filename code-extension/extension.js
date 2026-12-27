// Built into the private Code OSS installation. Everything in the shared
// directory is untrusted. Never put account state or manager IPC here.
const vscode = require("vscode");
const fs = require("node:fs/promises");
const path = require("node:path");
const { randomUUID } = require("node:crypto");

const dir = process.env.DIEHAO_BRIDGE_DIR;
const maxBytes = 256 * 1024;
const validText = text => typeof text === "string" && text.trim() && Buffer.byteLength(text) <= maxBytes;
const menus = new Set(["statusBar", "sidebar", "chatMessage", "commandPalette"]);

async function publish(file, data) {
  const temp = path.join(dir, randomUUID() + ".tmp");
  await fs.writeFile(temp, JSON.stringify(data), { flag: "wx", mode: 0o600 });
  await fs.rename(temp, path.join(dir, file));
}

// Only project commands that extension authors explicitly expose to Diehao.
// Check against actual VS Code command contributions again at execution time.
function contributions() {
  const actions = [];
  for (const ext of vscode.extensions.all) {
    if (ext.extensionKind !== vscode.ExtensionKind.Workspace) continue;
    const { contributes, diehao } = ext.packageJSON;
    if (!Array.isArray(diehao?.commands) || !Array.isArray(contributes?.commands)) continue;
    for (const entry of diehao.commands) {
      if (!entry || !menus.has(entry.menu) || typeof entry.command !== "string") continue;
      const cmd = contributes.commands.find(c => c.command === entry.command);
      const title = cmd?.title?.value ?? cmd?.title;
      if (typeof title === "string" && title.trim() && title.length <= 80)
        actions.push({ owner: ext.id, command: entry.command, title, menu: entry.menu });
      if (actions.length === 128) return actions;
    }
  }
  return actions;
}

exports.activate = async context => {
  if (!dir) return;
  const { window, commands, workspace } = vscode;
  const disposables = context.subscriptions;
  const history = [];
  const changes = new vscode.EventEmitter();
  const shared = new vscode.EventEmitter();
  const status = window.createStatusBarItem(vscode.StatusBarAlignment.Left, 80);
  status.command = "diehao.returnText";
  status.tooltip = "将选区或当前文档交回叠号，供你预览";
  const update = () => {
    status.text = "$(send) 叠号 · " + history.length;
    status.show();
    changes.fire(undefined);
  };
  const open = async (item = history[0]) => {
    if (!item || !validText(item.text)) return window.showInformationMessage("请在叠号中选择一条聊天消息");
    const doc = await workspace.openTextDocument({ language: "markdown", content: item.text });
    return window.showTextDocument(doc, { preview: false });
  };
  async function returnText(text) {
    if (!validText(text)) throw Error("请提供 1 至 256 KiB 的非空文本");
    await publish("result.json", { id: randomUUID(), text });
    window.setStatusBarMessage("$(check) 文本已交回叠号，可在工作台预览", 5000);
  }
  disposables.push(status, changes, shared,
    commands.registerCommand("diehao.openMessage", open),
    commands.registerCommand("diehao.returnText", async text => {
      const editor = window.activeTextEditor;
      if (typeof text !== "string") text = editor?.document.getText(editor.selection.isEmpty ? undefined : editor.selection);
      await returnText(text);
    }),
    window.registerTreeDataProvider("diehao.messages", {
      onDidChangeTreeData: changes.event,
      getChildren: () => history,
      getTreeItem(item) {
        const node = new vscode.TreeItem(item.text.replace(/\s+/g, " ").trim().slice(0, 80));
        node.command = { command: "diehao.openMessage", title: "打开", arguments: [item] };
        node.iconPath = new vscode.ThemeIcon("comment");
        return node;
      },
    })
  );
  update();
  const refresh = () => publish("actions.json", contributions());
  await refresh();
  disposables.push(vscode.extensions.onDidChange(() => void refresh().catch(console.error)));

  async function handle(request) {
    switch (request.kind) {
      case "extensions": return request.query
        ? commands.executeCommand("workbench.extensions.search", request.query)
        : commands.executeCommand("workbench.view.extensions");
      case "installed": return commands.executeCommand("workbench.extensions.search", "@installed");
      case "debug": return commands.executeCommand("workbench.action.showRuntimeExtensions");
      case "starter": {
        const uri = vscode.Uri.file(path.join(dir, "..", "workspace", "code-text-lab", "extension.js"));
        return window.showTextDocument(await workspace.openTextDocument(uri));
      }
      case "message": {
        if (!validText(request.text)) throw Error("分享的文本无效");
        const item = { text: request.text };
        history.unshift(item);
        if (history.length > 30) history.pop();
        update();
        shared.fire({ ...item });
        return open(item);
      }
      case "command": {
        const withText = request.text != null;
        const entry = contributions().find(a => a.owner === request.owner && a.command === request.command &&
          (a.menu === "chatMessage") === withText);
        if (!entry || (withText && !validText(request.text))) throw Error("扩展命令已不可用");
        const result = await commands.executeCommand(entry.command, ...(withText ? [{ text: request.text }] : []));
        if (validText(result)) await returnText(result);
        return;
      }
    }
  }

  let busy = false;
  async function receive() {
    if (busy) return;
    busy = true;
    try {
      for (const file of await fs.readdir(dir)) {
        if (!/^in-[0-9a-f-]{36}\.json$/.test(file)) continue;
        const source = path.join(dir, file);
        const claimed = source + ".claimed";
        try { await fs.rename(source, claimed); } catch { continue; }
        try {
          const stat = await fs.lstat(claimed);
          if (stat.isFile() && stat.size <= 2 * 1024 * 1024) {
            const input = JSON.parse(await fs.readFile(claimed, "utf8"));
            await handle(input);
          }
        } catch (e) {
          void window.showErrorMessage("叠号 · " + e.message);
        } finally { await fs.rm(claimed, { force: true }); }
      }
    } catch (e) {
      if (e.code !== "ENOENT") console.error(e);
    } finally { busy = false; }
  }
  const timer = setInterval(receive, 450);
  disposables.push({ dispose: () => clearInterval(timer) });
  void receive();
  return { onDidShareMessage: shared.event, returnText };
};
