# 在叠号中运行 VS Code 扩展

桌面版使用 [VSCodium REH Web 1.143.17232](https://github.com/VSCodium/vscodium/releases/tag/1.143.17232) 提供 Code OSS 编辑器和 Node 扩展宿主。扩展使用标准 `vscode` 模块、`package.json` 和 VSIX 格式。叠号提供安装入口、独立配置和消息交互。手机端及轻量扩展参见 [QuickJS 开发指南](workbench-extensions.md)。

## 首次使用

1. 打开「插件中心 → 工作台扩展 → Code 工作台与 VSIX 扩展」。也可以按 Ctrl + K 或 ⌘ + K 搜索 VSIX。
2. 选择「下载并安装运行包」。运行包约 100 MB，建议预留至少 600 MB 磁盘空间。无法访问 GitHub 时，展开「下载地址与校验值」，使用另一台设备下载对应平台的原始 tar.gz 文件，传回本机后选「选择离线运行包」。两条路径都会先校验固定的 SHA-256。
3. 先点「安装 Text Lab 示例」，再点「打开 Code 工作台」。等待左侧出现叠号图标和底部的「叠号 · 0」。若系统 WebView 不支持本机子域名或 Service Worker，关闭该窗口后选「使用系统浏览器打开」，推荐最新版 Chromium 内核浏览器。
4. 回到叠号，打开一条单聊或群聊消息的扩展菜单。选择「Text Lab · 整理选中消息」，命令将合并空白并把结果交给叠号预览。点击「复制结果」或「清除结果」。不会自动发送聊天消息。
5. 再选「在 Code 工作台打开这条消息」。消息会出现在叠号树视图和一个新的 Markdown 编辑器中。选中一段文字并按 Ctrl + Alt + L（macOS 为 ⌘ + Alt + L）。在 Text Lab 面板里编辑并点击「整理并交回」即可验证 Webview 双向通信。
6. 普通编辑器也支持交回文本。在选区菜单中选择「将选区或当前文档交回叠号」，或按 Ctrl + Alt + Enter（macOS 为 ⌘ + Alt + Enter）。无选区时会交回整篇文档。

## 安装、更新、切换版本

| 操作 | 入口 |
| --- | --- |
| 从市场安装 | 在叠号输入关键词，点击「扩展市场」。也可以在工作台内按 Ctrl + Shift + X 或 ⌘ + Shift + X 打开 Open VSX |
| 本地 VSIX | 保存工作并关闭 Code 工作台。在叠号点「安装本地 VSIX」，选择可信文件。上游安装器将其安装到独立配置 |
| 依赖与扩展包 | 使用 VS Code 标准的 `extensionDependencies` 和 `extensionPack`，依赖需要能在所配置的市场或本地扩展目录找到 |
| 停用、卸载、设置与更新 | 打开「管理已安装扩展」，在对应扩展的齿轮菜单操作。自动更新采用工作台的 `extensions.autoUpdate` 设置 |
| 回到旧版本 | 从扩展齿轮菜单选择 Install Another Version，选择市场提供的兼容版本。离线时可以先卸载，再通过本地 VSIX 安装指定版本。切换版本不会还原扩展自身的数据 |
| 排查问题 | 点击「查看运行中的扩展」查看激活状态。在 Code 工作台的 Output 面板选择 Extension Host 查看日志 |
| 关闭 | 关闭叠号内的编辑器窗口会停止服务。系统浏览器模式下，关闭标签页后还需在叠号点击「关闭 Code 工作台」。退出叠号也会停止服务 |

## 开发、调试、打包

点击「打开示例源码」，在 `extension.js` 设置断点，再按 F5。确认工作区内容可信后，Code OSS 会启动扩展开发窗口。若系统 WebView 阻止新窗口，可从叠号选择系统浏览器方式，或用桌面 VS Code 打开 [示例目录](../examples/code-text-lab)。在开发窗口运行 `Text Lab` 命令触发断点。样例源文件在首次启动时复制到工作区，此后不会覆盖本地改动。

标准 VSIX 可以直接使用编辑器、命令面板、快捷键、TreeDataProvider、状态栏、配置、Webview 及 Node 模块。若想在叠号主界面显示入口，在标准 `contributes.commands` 之外附加 `diehao.commands`。普通 VS Code 会忽略这个应用专用字段。

```json
{
  "contributes": {
    "commands": [
      { "command": "example.clean", "title": "整理消息" }
    ]
  },
  "diehao": {
    "commands": [
      { "command": "example.clean", "menu": "chatMessage" }
    ]
  }
}
```

```js
const vscode = require("vscode");

exports.activate = context => {
  context.subscriptions.push(vscode.commands.registerCommand("example.clean", message => {
    if (typeof message?.text === "string") return message.text.trim();
  }));
};
```

| menu | 叠号入口 | 参数 |
| --- | --- | --- |
| `chatMessage` | 选中消息的操作区 | `{text}`，只包含正文 |
| `sidebar` | 侧边栏工作台命令 | 无 |
| `statusBar` | 顶栏 Code 状态按钮 | 无 |
| `commandPalette` | Ctrl + K 或 ⌘ + K | 无 |

工作台开启时会收集可用的工作区扩展显式公开的命令。普通命令也能从叠号命令面板搜索。仅处理来自已声明命令的操作，文本限制为非空且不超过 256 KiB。命令直接返回字符串即可交回叠号。异步面板也可以调用 `vscode.commands.executeCommand("diehao.returnText", text)`。内置扩展 `diehao.workbench` 导出 `onDidShareMessage` 和 `returnText`，事件只覆盖用户主动分享到编辑器的正文。

在仓库根目录执行下列命令重新打包。对自己的扩展，替换扩展名、发布者与命令 ID，并确保许可证允许分发。

```sh
cd examples/code-text-lab
npx --yes @vscode/vsce@3.6.2 package --allow-missing-repository --no-dependencies -o ../code-text-lab.vsix
```

## 运行环境和安全边界

- 运行包支持 Windows x64、macOS x64 / arm64 和 Linux x64 / arm64。Node 由 VSCodium 提供。应用不会自动下载安装，也不会修改系统 VS Code 的配置或插件目录。
- 这是 Code OSS 的浏览器工作台和本地 Node 扩展宿主。需要 Electron 私有接口、特定二进制平台、微软专有服务或特定许可的扩展可能无法使用。Open VSX 与 Microsoft Marketplace 的上架范围不同。市场、扩展更新和某些扩展自身的服务需要网络。
- **安装 VSIX 相当于信任本机应用代码。** 扩展能以当前用户身份读写文件、启动进程和联网。即使叠号没有通过桥接接口提供凭据，Node 扩展也可能访问当前用户有权读取的文件。只使用可信来源。工作区信任提示由上游工作台控制。
- 运行文件、配置、示例和本地会话目录位于应用数据目录的 `code-workbench` 下。服务监听回环地址，使用临时连接令牌。编辑器和脚本面板分别使用 `editor.diehao.localhost` 和独立的子域名。面板引导文件来自已经校验的发行包。编辑器窗口不具备账号管理页的 Tauri 权限。
- 桥接只传递主动分享的文本和命令。最近 30 条共享消息保存在当前扩展宿主的树视图中。正常关闭会删除临时会话目录。叠号保留最近一次返回结果供预览，清除结果或退出应用后释放。编辑器备份、历史记录及第三方扩展可能另行保留数据。

## 回归测试

桌面 Rust 测试验证包摘要、参数和内置示例的一致性。端到端测试使用临时配置，解压校验后的真实发行包、安装示例 VSIX、启动工作台，并通过 Chromium 验证聊天命令、编辑器、Webview、结果回传和扩展管理。需要 Python 3、Playwright、Chromium 和与当前平台匹配的压缩包。测试完成后删除临时配置。

```sh
cargo test --locked --manifest-path src-tauri/Cargo.toml --lib code_workbench::tests
DIEHAO_TEST_CODE_ARCHIVE=/absolute/path/to/vscodium-reh-web.tar.gz \
DIEHAO_TEST_CHROMIUM=/usr/bin/chromium \
cargo test --locked --manifest-path src-tauri/Cargo.toml --lib code_workbench::tests::code_oss_end_to_end -- --ignored
```
