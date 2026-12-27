/** Types available in diehao.extension/1. The runtime provides the diehao module. */
declare module "diehao" {
  export type Json = null | string | boolean | number | Json[] | { [key: string]: Json };
  export type Result<T> = T | Promise<T>;
  export interface Disposable { dispose(): void }
  export interface ExtensionContext {
    readonly extensionId: string;
    readonly subscriptions: Disposable[];
    readonly storage: {
      get<T extends Json>(key: string, fallback: T): T;
      update(key: string, value: Json | undefined): void;
    };
  }
  export interface SelectedMessage { text: string }
  export interface CommandInput { input: string }
  export interface SentMessage { scope: "direct" | "group"; text: string }
  export interface ReceivedMessage { scope: "direct" | "group"; text: string }
  export interface AccountChange { providerId: string | null }
  export namespace commands {
    function registerCommand<T = CommandInput>(id: string, handler: (args: T) => Result<Json | void>): Disposable;
    /** Remote commands require imports, exportTo and per-call approval. Returns the JSON result. */
    function executeCommand(id: string, args: Json): Promise<Json | void>;
  }
  export namespace tools {
    function registerTool(id: string, handler: (args: CommandInput) => Result<Json | void>): Disposable;
    function executeTool(id: string, args: CommandInput): Promise<Json | void>;
  }
  export namespace agents {
    /** Await each call before starting the next. The user reviews the prompt and selects the account. */
    function invoke(args: {prompt: string}): Promise<{text: string}>;
    function listProviders(): Array<{id: string; name: string}>;
  }
  export namespace chat {
    function onDidReceiveMessage(handler: (message: ReceivedMessage) => Result<void>): Disposable;
    function onDidSendMessage(handler: (message: SentMessage) => Result<void>): Disposable;
  }
  export namespace accounts {
    function onDidChangeActiveAccount(handler: (account: AccountChange) => Result<void>): Disposable;
  }
  export namespace configuration {
    function get<T extends string | number | boolean>(key: string): T | undefined;
  }
  export type ViewControl =
    | { type: "heading" | "text"; text: string }
    | { type: "input"; key: string; label: string; value?: string; multiline?: boolean }
    | { type: "select"; key: string; label: string; value: string; options: string[] }
    | { type: "button"; key: string; label: string }
    | { type: "section"; label: string; controls: ViewControl[] };
  export namespace window {
    /** Await one button press. The host renders these controls in a script-free iframe. */
    function showWebviewPanel(view: { title: string; controls: ViewControl[] }): Promise<{
      action: string;
      values: Record<string, string>;
    }>;
    function showInformationMessage(text: string): void;
    function showPanel(title: string, text: string): void;
  }
}
