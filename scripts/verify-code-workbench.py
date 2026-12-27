"""Browser half of the opt-in Rust Code OSS smoke test. Uses a disposable profile."""

import json
import os
import sys
import time
from playwright.sync_api import sync_playwright


def send(request=None):
    print(json.dumps(request), flush=True)
    return json.loads(sys.stdin.readline())


def wait(page, predicate, message, seconds=45):
    deadline = time.monotonic() + seconds
    while time.monotonic() < deadline:
        if predicate():
            return
        page.wait_for_timeout(350)
    raise AssertionError(message)


def test(page, url):
    # The server URL contains a short-lived cookie bootstrap token. No logging.
    page.goto(url, wait_until="domcontentloaded", timeout=60000)
    status = lambda: send()
    wait(page, lambda: status()["actions"], "No registered VSIX actions")
    actions = status()["actions"]
    assert {"chatMessage", "sidebar", "statusBar"}.issubset({a["menu"] for a in actions})

    def command(menu, **args):
        a = next(a for a in actions if a["menu"] == menu)
        send(dict(kind="command", owner=a["owner"], command=a["command"], **args))

    def output():
        return (status()["output"] or {}).get("text")

    body = page.locator("body")
    send({"kind": "message", "text": "FirstDraft from chat"})
    wait(page, lambda: "FirstDraft" in body.inner_text(), "Editor did not open the shared message")
    command("chatMessage", text="  hello    world ")
    wait(page, lambda: output() == "hello world", "VSIX did not return text")
    command("sidebar")
    wait(page, lambda: any(f.get_by_label("正文").count() for f in page.frames), "No scripted Webview")
    frame = next(f for f in page.frames if f.get_by_label("正文").count())
    field = frame.get_by_label("正文")
    wait(page, lambda: "FirstDraft" in field.input_value(), "Webview did not receive the document")
    field.fill("来自    Webview")
    frame.get_by_text("整理并交回").click()
    wait(page, lambda: output() == "来自 Webview", "No Webview reply")
    send({"kind": "installed"})
    wait(page, lambda: "文本实验室" in body.inner_text(), "Installed VSIX not listed")
    send({"kind": "debug"})
    wait(page, lambda: "Running Extensions" in body.inner_text(), "Running extensions not visible")
    send({"kind": "starter"})
    wait(page, lambda: "extension.js" in page.title(), "Starter project did not open")


if __name__ == "__main__":
    target = json.loads(sys.stdin.readline())
    try:
        with sync_playwright() as playwright:
            browser = playwright.chromium.launch(
                executable_path=os.environ.get("DIEHAO_TEST_CHROMIUM"), headless=True
            )
            test(browser.new_page(locale="en-US"), target)
            browser.close()
    except Exception as error:
        # Keep the private URL out of failure diagnostics, including Playwright's call log.
        print(str(error).replace(target, "[local workbench]"), file=sys.stderr)
        sys.exit(1)
