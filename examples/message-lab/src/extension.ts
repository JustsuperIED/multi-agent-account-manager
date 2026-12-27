import * as app from "diehao";

export function activate(context: app.ExtensionContext) {
  const id = context.extensionId;
  const count = () => context.storage.get<number>("total", 0);

  app.tools.registerTool(id + ".analyze", ({ input }) => {
    const source = app.configuration.get<boolean>("spaces") ? input : input.replace(/\s/gu, "");
    const chars = Array.from(source).length;
    const lines = input.split(/\r?\n/).length;
    context.storage.update("total", count() + 1);
    const summary = `${chars} 个字符  ·  ${lines} 行`;
    app.window.showPanel("文本统计", summary + `\n累计分析 ${count()} 次`);
    return summary;
  });

  app.commands.registerCommand<app.SelectedMessage>(id + ".count", async ({ text }) => {
    await app.tools.executeTool(id + ".analyze", { input: text });
  });

  app.commands.registerCommand(id + ".summary", () => {
    app.window.showPanel("消息统计", `累计分析 ${count()} 次\n在单聊或群聊的消息操作区选择「扩展」即可开始分析。`);
  });

  app.commands.registerCommand(id + ".reset", () => {
    context.storage.update("total", 0);
    app.window.showInformationMessage("已清零统计次数");
  });
}
