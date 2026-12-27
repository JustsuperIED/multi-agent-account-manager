import * as app from "diehao";
import { cleanDraft } from "./format";

export function activate(ctx: app.ExtensionContext) {
  app.commands.registerCommand(ctx.extensionId + ".open", async () => {
    let text = "";
    let format = "保留换行";
    let summary = "";
    for (let pass = 0; pass < 12; pass++) {
      const { action, values } = await app.window.showWebviewPanel({
        title: "写作台",
        controls: [
          { type: "input", key: "draft", label: "草稿", multiline: true, value: text },
          { type: "select", key: "format", label: "整理方式", value: format, options: ["保留换行", "合并为一段"] },
          { type: "button", key: "format-text", label: "整理空白" },
          { type: "button", key: "stats", label: "统计字数" },
          { type: "button", key: "finish", label: "完成" },
          { type: "text", text: summary },
          { type: "section", label: "使用说明", controls: [
            { type: "text", text: "整理会清除每行首尾空白。统计字数需另装「消息统计」1.1 版，确认后才会把草稿交给它。关闭窗口会丢弃草稿。" },
          ] },
        ],
      });
      text = values.draft;
      format = values.format;
      if (action === "finish") break;
      if (action === "format-text") {
        text = cleanDraft(text, format);
        summary = "已整理，可继续编辑。";
      } else {
        try {
          const result = await app.commands.executeCommand("sample.message-lab.analyze", { input: text });
          summary = typeof result === "string" ? result : "没有统计结果";
        } catch {
          summary = "统计暂不可用。请检查「消息统计」1.1 版是否已安装并启用。";
        }
      }
    }
    app.window.showPanel("完成稿", text);
  });
}
