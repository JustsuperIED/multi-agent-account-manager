# 叠号工作台扩展开发指南

工作台扩展为单聊、群聊、侧边栏和命令面板添加功能。要接入一个新的 AI 服务，请继续使用 [DAP 协议插件](agent-plugin-system-design.md)。两套插件使用独立的安装目录和生命周期。工作台扩展可以请求已安装的协议服务处理文本。

## 先试用

1. 打开「插件中心 → 工作台扩展」，或按 Ctrl + K（macOS 用 ⌘ + K）搜索「管理工作台扩展」。
2. 点击「试用示例 · 消息统计」，核对权限、命令和摘要，确认安装。
3. 在单聊的消息操作区点击「扩展」，或在群聊的消息操作区点击「⋯」。选择「统计这条消息」。也可以直接在扩展列表选择「统计输入的文本」。
4. 在桌面端按 Alt + Shift + M 查看累计次数。修改「将空白字符计入总数」后保存，再处理同一条消息。
5. 要验证异步调用，导入 [消息翻译](../examples/chat-translator.dhx.json)，选中一条消息后点击「翻译这条消息」。检查提示词，选择已登录的协议账号，点击「确认并发送一次」。发送可能消耗该账号的额度。关闭确认页可以放弃未发送的请求。

受限发行渠道遵循现有的本地插件开关。工作台的导入入口仅接受本地 `.dhx.json` 扩展包。现有 Agent 市场和 `.dhpkg` 安装流程保持独立。

## 编写第一个扩展

运行 `npm ci`，复制 [消息统计源码](../examples/message-lab) 或 [消息翻译源码](../examples/chat-translator)。编辑扩展目录里的 `package.json` 和 `src/extension.ts`。仓库的 [类型声明](../extension-sdk/index.d.ts) 支持编辑器补全。

```json
{
  "name": "greeting",
  "version": "1.0.0",
  "main": "src/extension.ts",
  "diehao": {
    "schema": "diehao.extension/1",
    "id": "example.greeting",
    "name": "问候",
    "permissions": [],
    "contributes": {
      "commands": [
        { "command": "example.greeting.hello", "title": "打个招呼", "menu": "commandPalette" }
      ]
    }
  }
}
```

```ts
import * as app from "diehao";

export function activate(ctx: app.ExtensionContext) {
  app.commands.registerCommand(ctx.extensionId + ".hello", () => {
    app.window.showInformationMessage("你好！");
  });
}

export function deactivate() {
  // 在这里做必要的清理。宿主随后释放已登记的订阅。
}
```

在仓库根目录打包。最后一个参数可选，默认在扩展目录旁生成同名包。

```sh
npm run extension:pack -- examples/message-lab
npm run extension:pack -- examples/chat-translator
```

打包器对单文件 TypeScript 入口进行类型检查，生成 CommonJS 代码。运行时只提供 `diehao` 模块。不要使用 Node.js 内置模块、第三方 npm 运行时依赖或浏览器对象。生成的 JSON 包含 `manifest` 和 `code`。导入时，宿主校验实际清单并只编译脚本。用户确认时，宿主重新核验同一包的 SHA-256。摘要用于检测文件变化，无法证明作者身份。

## 清单和生命周期

- ID 格式为 `作者.名称`。每段以小写英文字母开头，可使用小写字母、数字和短横线，每段最多 48 个字符。本地包不可使用 `official` 作者名。版本格式为三个以点分隔的非负整数。
- 命令 ID 为 `扩展ID.动作名`。动作名遵守上述单段规则。最多 32 个命令，每个命令须在激活完成前注册。首次调用会自动激活。
- `activationEvents` 可包含 `onStartupFinished`、`onDidSendMessage`、`onDidChangeActiveAccount`。启动事件触发 `activate`。其余事件首次触发时先激活，再投递给对应监听器。未声明的事件不会投递。
- `contributes.configuration` 中每项包括 `key`、`title` 和 `default`。默认值为字符串、布尔或 32 位整数，最多 16 项。调用 `app.configuration.get("key")` 读取。保存配置后宿主销毁原上下文，根据激活条件重新启动。
- 各插件使用独立的 QuickJS 上下文。命令和事件订阅会自动登记，可以调用返回句柄的 `dispose()` 提前释放。也可以把自己的可释放对象加入 `ctx.subscriptions`。停用、重载、卸载、正常退出时宿主尝试执行 `deactivate` 并清理资源。超时或执行失败时会丢弃异常上下文。重新加载使用已安装的代码，修改源码后需要重新打包导入。
- 停用和重载保留扩展的本地配置与数据。卸载或以同 ID 的本地包覆盖安装会清除原扩展数据。工作台扩展没有跨设备同步。最近的事件输出仅保留在内存中，可从工作台列表查看。

| 扩展位置 | menu | 注册方式 | 输入 |
|---|---|---|---|
| 命令面板 | `commandPalette` | `commands.registerCommand` | 空输入 |
| 桌面侧边栏 | `sidebar` | `commands.registerCommand` | 空输入 |
| 消息操作 | `chatMessage` | `commands.registerCommand` | `{ text }` |
| 文本工具 | `tool` | `tools.registerTool` | `{ input }` |

命令面板也会列出侧边栏和文本工具命令。除消息命令外可声明 `keybinding`，例如 `Alt+Shift+M`。启用的扩展之间不能重复。快捷键仅在桌面应用获得焦点且用户未编辑文本、未打开弹窗时触发。文本工具可由用户或同一扩展的代码调用，不自动注册成模型可调用的系统工具。

## 权限与数据

| 权限 | 提供的能力 |
|---|---|
| `chat.readSelectedMessage` | 仅将用户手动选中消息的正文交给对应消息命令 |
| `chat.readSentMessages` | 订阅 `app.chat.onDidSendMessage`，获得管理页通过单聊或群聊发送命令提交成功的文本和范围。提交成功不代表模型已回复 |
| `accounts.readActiveProvider` | 订阅 `app.accounts.onDidChangeActiveAccount`，获得活动服务 ID 或 null |
| `agents.listProviders` | `app.agents.listProviders()` 返回激活时可用服务的名称和 ID |
| `agents.invoke` | 交互命令可请求一次由用户确认的文本对话，成功后取得回复正文 |
| `storage` | `ctx.storage.get(key, fallback)` 和 `ctx.storage.update(key, value)` 读写独立 JSON 数据，传入 undefined 删除键 |

宿主不会向工作台脚本提供原始账号凭据、代理设置、文件系统、直接网络访问或 Tauri 命令。扩展配置和本地数据以 JSON 保存，不能用于保存密钥。扩展脚本在宿主进程内运行，独立的上下文无法提供操作系统进程级隔离。请只安装来自可信来源的包。

```ts
app.commands.registerCommand<app.SelectedMessage>("sample.translator.translate", async ({ text }) => {
  const reply = await app.agents.invoke({ prompt: "翻译为中文\\n" + text });
  app.window.showPanel("译文", reply.text);
});
```

请求会让当前命令暂停，等待用户选择账号。后台事件和激活函数不能发起调用。一次性请求标识与当前扩展实例绑定，批准后无法重复使用。确认等待上限为 5 分钟，网络调用上限为 180 秒。关闭窗口、停用、重载可以阻止回复交给旧实例，已经发送到服务端的请求无法撤回。发生错误或取消后本次执行结束。宿主不自动继续需要额外审批的操作。

## 资源限制和测试

每个上下文内存上限 32 MiB，单次 JS 执行预算 3 秒。最多安装 32 个、同时激活 8 个扩展。脚本连同运行时引导代码不得超过 128 KiB，扩展包不超过 256 KiB。每个扩展最多保存 256 个键、64 KiB 数据。所选消息和 Agent 回复上限为 256 KiB，Agent 提示词为 64 KiB，工具输入为 8 KiB。每次返回给宿主的 JSON 总计不超过 128 KiB。

事件为尽力投递。工作线程队列已满、扩展等待 Agent 回复、扩展出错或消息超过大小限制时，事件可能跳过。不要依靠该机制进行完整聊天归档。界面只渲染宿主提供的纯文本面板，不加载插件 HTML。

```sh
npm run build
npx tsc -p examples
cargo check --locked --tests --manifest-path src-tauri/Cargo.toml
cargo test --locked --manifest-path src-tauri/Cargo.toml --lib workbench::tests
```

本规范使用叠号自己的 SDK，不支持直接运行 VS Code 的 `.vsix` 包。Node.js 扩展宿主、任意 WebView 页面、跨扩展命令和工作台在线市场尚未提供。
