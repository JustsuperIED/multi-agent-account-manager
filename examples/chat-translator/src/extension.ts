import * as app from "diehao";

export function activate(context: app.ExtensionContext) {
  app.commands.registerCommand<app.SelectedMessage>(context.extensionId + ".translate", async ({ text }) => {
    const language = app.configuration.get<string>("language") || "简体中文";
    const result = await app.agents.invoke({
      prompt: `将下列内容翻译为${language}，仅返回译文。\n\n${text}`
    });
    app.window.showPanel("翻译结果", result.text);
  });
}
