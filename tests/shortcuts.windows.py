"""Run with Python 3.11+ and Playwright after building the Windows release binary."""

import os
import re
import shutil
import subprocess
import tempfile
import time
from contextlib import contextmanager
from pathlib import Path

from playwright.sync_api import expect, sync_playwright


BINARY = Path(__file__).resolve().parents[1] / "target/release/lightweight-git.exe"


def create_fixture(root):
    repo = root / "repo"
    repo.mkdir()
    env = {k: v for k, v in os.environ.items() if not k.startswith(("GIT_", "LIGHTWEIGHT_GIT_", "WEBVIEW2_"))}
    config = root / "gitconfig"
    config.write_text("[user]\nname = Test\nemail = test@example.invalid\n[core]\nautocrlf = false\n", encoding="utf-8")
    seeds = root / "repos.txt"
    seeds.write_text(str(repo), encoding="utf-8")
    env.update(
        GIT_CONFIG_GLOBAL=str(config),
        GIT_CONFIG_NOSYSTEM="1",
        GIT_TERMINAL_PROMPT="0",
        LIGHTWEIGHT_GIT_DATA_DIR=str(root / "data"),
        LIGHTWEIGHT_GIT_SEED_REPOS_FILE=str(seeds),
        WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS="--remote-debugging-port=0",
    )

    def git(*args):
        return subprocess.check_output(["git", *args], cwd=repo, env=env, text=True).strip()

    git("init", "-q", "-b", "main")
    for name in ("a.txt", "b.txt"):
        (repo / name).write_bytes(b"base\n")
    git("add", ".")
    git("commit", "-qm", "base")
    for name in ("a.txt", "b.txt"):
        (repo / name).write_bytes(b"changed\n")
    return env, git


@contextmanager
def desktop(root, env, driver):
    # Read the port only from this launch's isolated WebView2 profile.
    port_file = root / "data/webview/EBWebView/DevToolsActivePort"
    port_file.unlink(missing_ok=True)
    startup = subprocess.STARTUPINFO()
    startup.dwFlags |= subprocess.STARTF_USESHOWWINDOW
    startup.wShowWindow = subprocess.SW_HIDE
    app = subprocess.Popen([root / BINARY.name], cwd=root, env=env, startupinfo=startup)
    try:
        deadline = time.monotonic() + 20
        while not port_file.exists() or not port_file.stat().st_size:
            if app.poll() is not None or time.monotonic() >= deadline:
                raise RuntimeError("The test WebView did not start")
            time.sleep(0.1)
        port = int(port_file.read_text().splitlines()[0])
        browser = driver.chromium.connect_over_cdp(f"http://127.0.0.1:{port}")
        try:
            context = browser.contexts[0]
            page = context.pages[0] if context.pages else context.wait_for_event("page")
            page.set_default_timeout(8000)
            expect(page).to_have_url(re.compile(r"^(https?://tauri\.localhost|tauri://localhost)/"))
            expect(page.locator(".changes-pane .file-row")).to_have_count(2)
            yield page
        finally:
            browser.close()
    finally:
        if app.poll() is None:
            app.terminate()
        app.wait(timeout=10)


def close_dialog(page):
    page.keyboard.press("Escape")
    expect(page.locator("[role=dialog]")).to_have_count(0)


def check_binding(page):
    key = page.keyboard.press
    key("F1")
    page.locator('.settings-panel input[type=search]').fill("预览提交")
    binding = page.get_by_role("textbox", name="预览提交", exact=True)
    binding.click()
    key("Control+k")
    expect(page.locator(".key-error")).to_be_visible()
    key("Escape")
    expect(binding).to_have_value("Ctrl+Enter")
    binding.click()
    key("Control+Shift+j")
    expect(binding).to_have_value("Ctrl+Shift+J")
    close_dialog(page)
    expect(page.locator(".commit-textarea")).to_have_attribute("placeholder", re.compile(r"Ctrl\+Shift\+J"))


def check_previews(page):
    key = page.keyboard.press
    key("Alt+0")
    expect(page.locator(".file-row").first).to_be_focused()
    key("Space")
    expect(page.locator(".file-row input").first).to_be_checked()
    key("Control+k")
    message = page.locator(".commit-textarea")
    expect(message).to_be_focused()
    expect(message).to_have_attribute("placeholder", re.compile(r"Ctrl\+Shift\+J"))
    message.fill("preview only")
    key("Control+Enter")
    key("Control+Shift+j")
    expect(page.locator(".modal-foot .btn-primary")).to_have_text("确认提交")
    key("F1")
    expect(page.locator(".keymap-table")).to_have_count(0)
    close_dialog(page)
    key("Control+k")
    key("Control+Shift+Enter")
    expect(page.locator(".modal-foot .btn-primary")).to_have_text("确认提交并推送")
    close_dialog(page)


def check_index(page, git):
    key = page.keyboard.press
    page.locator(".mode-chip").click()
    unstaged = page.locator('[data-ctx-key="unstaged:a.txt"]')
    staged = page.locator('[data-ctx-key="staged:a.txt"]')
    unstaged.click()
    key("Alt+s")
    expect(staged).to_be_visible()
    assert git("diff", "--cached", "--name-only") == "a.txt"
    staged.click()
    key("Alt+u")
    expect(unstaged).to_be_visible()
    assert git("diff", "--cached", "--name-only") == ""


def main():
    if os.name != "nt":
        raise SystemExit("This test needs Windows and WebView2.")
    fixture = tempfile.TemporaryDirectory(prefix="lightweight-git-keys-")
    try:
        root = Path(fixture.name)
        shutil.copyfile(BINARY, root / BINARY.name)
        env, git = create_fixture(root)
        original = git("rev-parse", "HEAD"), git("diff", "--binary")
        with sync_playwright() as driver:
            with desktop(root, env, driver) as page:
                check_binding(page)
            with desktop(root, env, driver) as page:
                check_previews(page)
                check_index(page, git)
        assert (git("rev-parse", "HEAD"), git("diff", "--binary")) == original
    finally:
        # WebView2 may release cache handles shortly after the host process exits.
        deadline = time.monotonic() + 10
        while True:
            try:
                fixture.cleanup()
                break
            except OSError as exc:
                if exc.winerror not in (5, 32, 145) or time.monotonic() >= deadline:
                    raise
                time.sleep(0.2)
    print("Passed shortcut persistence, commit previews, focused staging and repository checks.")


if __name__ == "__main__":
    main()
