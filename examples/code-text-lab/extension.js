const vscode = require("vscode");
const { randomBytes } = require("node:crypto");

function clean(text) {
  return vscode.workspace.getConfiguration("textLab").get("collapseSpaces", true)
    ? text.trim().replace(/\s+/gu, " ") : text.trim();
}

exports.activate = context => {
  const { commands, window } = vscode;
  context.subscriptions.push(
    commands.registerCommand("textLab.clean", async message => {
      if (typeof message?.text === "string") return clean(message.text);
      const editor = window.activeTextEditor;
      if (editor && !editor.selection.isEmpty)
        await editor.edit(edit => edit.replace(editor.selection, clean(editor.document.getText(editor.selection))));
    }),
    commands.registerCommand("textLab.open", () => {
      const editor = window.activeTextEditor;
      const text = editor?.document.getText(editor.selection.isEmpty ? undefined : editor.selection) ?? "";
      const panel = window.createWebviewPanel("textLab", "Text Lab", vscode.ViewColumn.One,
        { enableScripts: true, localResourceRoots: [], retainContextWhenHidden: true });
      const nonce = randomBytes(16).toString("hex");
      panel.webview.onDidReceiveMessage(async msg => {
        if (msg?.kind === "ready") await panel.webview.postMessage({ text });
        if (msg?.kind !== "clean" || typeof msg.text !== "string") return;
        const result = clean(msg.text);
        await panel.webview.postMessage({ text: result });
        if (vscode.extensions.getExtension("diehao.workbench")) {
          await commands.executeCommand("diehao.returnText", result);
        } else {
          await vscode.env.clipboard.writeText(result);
        }
      }, undefined, context.subscriptions);
      panel.webview.html = `<!doctype html><html lang="zh"><head>
        <meta http-equiv="Content-Security-Policy" content="default-src 'none'; style-src 'nonce-${nonce}'; script-src 'nonce-${nonce}'">
        <style nonce="${nonce}">
          main{max-width:760px;margin:8vh auto}h1{font-weight:500}
          textarea{box-sizing:border-box;width:100%;padding:1em;height:36vh;font:inherit;line-height:1.6;
            color:var(--vscode-input-foreground);background:var(--vscode-input-background);border:1px solid var(--vscode-focusBorder)}
          button{border:0;margin-top:1em;padding:.7em 1.4em;cursor:pointer;
            background:var(--vscode-button-background);color:var(--vscode-button-foreground)}
        </style></head><body><main><h1>Text Lab</h1>
        <textarea aria-label="正文"></textarea><button>整理并交回</button></main>
        <script nonce="${nonce}">
          const host = acquireVsCodeApi();
          const input = document.querySelector('textarea');
          window.addEventListener('message', e => { input.value = e.data.text; });
          document.querySelector('button').onclick = () => host.postMessage({kind:'clean',text:input.value});
          host.postMessage({kind:'ready'});
        </script></body></html>`;
    })
  );
};
