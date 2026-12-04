"""LIVE=1 run.sh: the real app against real Claude and whisper-server, from the user's own saved state."""
import json, re, subprocess, sys, time, traceback, wave
from selenium import webdriver
from selenium.webdriver.common.by import By
from selenium.webdriver.common.keys import Keys
from selenium.webdriver.common.options import ArgOptions
from selenium.common.exceptions import WebDriverException

E = "/home/v/s/other/cluers/tmp/e2e"
R = E + "/run"
LOG = R + "/home/.local/state/pluely/pluely.log"  # the app's own log (src-tauri/src/logging.rs)
FIX = "/home/v/s/other/cluers/src-tauri/tests/fixtures/vad/pauses_48000.wav"
SYS, MIC_SINK, MIC_SRC = "cluers_e2e_sys", "cluers_e2e_mic", "cluers_e2e_micsrc"
T0 = time.time()


def say(*a):
    print(f"[{time.time() - T0:7.2f}]", *a, flush=True)


def clip(name, start, end):
    out = f"{R}/{name}.wav"
    with wave.open(FIX) as w:
        sr = w.getframerate()
        w.setpos(int(start * sr))
        frames = w.readframes(int((end - start) * sr))
        params = w.getparams()
    with wave.open(out, "wb") as o:
        o.setparams(params)
        o.writeframes(frames)
    return out


Q123 = clip("q123", 0.6, 11.6)
U1 = clip("u1", 0.6, 3.9)


def play(sink, wav):
    subprocess.run(["paplay", "-d", sink, wav], check=True)


def log_count(pat):
    return len(re.findall(pat, open(LOG).read()))


def wait(cond, timeout, what):
    end = time.time() + timeout
    while time.time() < end:
        v = cond()
        if v:
            return v
        time.sleep(0.2)
    raise AssertionError(f"timeout ({timeout}s) waiting for {what}")


def no_failures():
    bad = log_count(r"llm failed|stt failed")
    assert not bad, "pluely.log: " + "; ".join(l for l in open(LOG).read().splitlines() if "failed" in l)[-1500:]


shots = 0


def shot(name):
    global shots
    shots += 1
    p = f"{R}/{shots:02d}-{name}.png"
    subprocess.run(["grim", p], check=True)
    say("screenshot", p)


opts = ArgOptions()
opts.set_capability("browserName", "wry")
opts.set_capability("tauri:options", {"application": R + "/pluely", "args": ["--screenshots", "HEADLESS-1"] if "screenshot" in sys.argv else []})
d = webdriver.Remote("http://127.0.0.1:14444", options=opts)
d.implicitly_wait(0)


def main_window():
    def find():
        for h in d.window_handles:
            d.switch_to.window(h)
            try:
                if d.execute_script("return location.pathname") == "/":
                    return True
            except WebDriverException as e:  # webview still loading; retried by wait()
                say("window not ready", h, e.msg)
    wait(find, 20, "overlay window")


def btn(title):
    els = d.find_elements(By.XPATH, f"//*[@title={json.dumps(title)} or @data-original-title={json.dumps(title)}]")
    return els[0] if els else None


def click(title, timeout=10):
    e = wait(lambda: (b := btn(title)) and b.is_enabled() and b, timeout, f"button {title!r}")
    e.click()
    say("clicked", title)


def click_text(text, timeout=10):
    xp = f"//button[contains(normalize-space(.), {json.dumps(text)})]"
    e = wait(lambda: next((b for b in d.find_elements(By.XPATH, xp) if b.is_enabled()), None), timeout, f"button text {text!r}")
    e.click()
    say("clicked text", text)


def body():
    return d.find_element(By.TAG_NAME, "body").text


def setup():
    main_window()
    wait(lambda: btn("Toggle voice input"), 20, "overlay")
    sel = {k: d.execute_script("return localStorage.getItem(arguments[0])", k) for k in ["curl_selected_ai_provider", "curl_selected_stt_provider", "pluely_api_enabled"]}
    say("user state", sel)
    assert json.loads(sel["curl_selected_ai_provider"])["provider"] == "claude-subscription", sel
    assert json.loads(sel["curl_selected_stt_provider"])["provider"] == "whisper-local", sel
    # only the devices are the test's: the user's real mic and speakers stay out of it
    d.execute_script("localStorage.setItem('selected_audio_devices', arguments[0])", json.dumps({"input": {"id": MIC_SRC, "name": MIC_SRC}, "output": {"id": SYS, "name": SYS}}))
    for h in d.window_handles:
        d.switch_to.window(h)
        d.refresh()
    main_window()
    wait(lambda: btn("Toggle voice input"), 20, "overlay after reload")
    time.sleep(2)
    shot("startup")


def typed():
    n = log_count("llm ok")
    inp = d.find_element(By.XPATH, "//input[@placeholder='Ask me anything...']")
    inp.send_keys("Reply with exactly one word: PINEAPPLE", Keys.ENTER)
    wait(lambda: log_count("llm ok") > n or log_count("llm failed"), 90, "llm ok")
    no_failures()
    wait(lambda: "PINEAPPLE" in body(), 10, "answer rendered")
    shot("typed")
    d.find_element(By.TAG_NAME, "body").send_keys(Keys.ESCAPE)
    time.sleep(1)


def ptt():
    s, n = log_count("stt ok"), log_count("llm ok")
    click("Toggle voice input")
    wait(lambda: (b := btn("Send to AI")) and b.is_enabled(), 10, "recorder started")
    play(MIC_SINK, U1)
    time.sleep(0.5)
    click("Send to AI")
    wait(lambda: log_count("stt ok") > s or log_count("stt failed"), 30, "stt ok")
    no_failures()
    wait(lambda: log_count("llm ok") > n or log_count("llm failed"), 90, "llm ok")
    no_failures()
    time.sleep(1)
    say("page", body()[:600])
    shot("ptt")
    d.find_element(By.TAG_NAME, "body").send_keys(Keys.ESCAPE)
    time.sleep(1)


def vad():
    s, n = log_count("stt ok"), log_count("llm ok")
    click("Start system audio capture")
    wait(lambda: "Auto-detect" in body(), 15, "capture popover")
    click_text("Auto-detect")
    time.sleep(3)
    play(SYS, Q123)
    wait(lambda: log_count("llm ok") > n or log_count("llm failed|stt failed"), 90, "answer to the heard question")
    no_failures()
    say("stt ok", log_count("stt ok") - s, "llm ok", log_count("llm ok") - n)
    time.sleep(1)
    say("page", body()[:800])
    shot("vad")
    click("Stop system audio capture")


def screenshot():
    """Run with only this scenario (it launches with --screenshots HEADLESS-1): no shot yet, so the model takes one with the tool; then the button."""
    wait(lambda: btn("Take screenshot (screenshots on)"), 10, "screenshots on at startup")
    n, t = log_count("llm ok"), log_count("tool round")
    inp = d.find_element(By.XPATH, "//input[@placeholder='Ask me anything...']")
    inp.send_keys("What's on my screen right now? Look at it before answering, in two sentences.", Keys.ENTER)
    wait(lambda: log_count("llm ok") > n or log_count("llm failed"), 120, "llm ok")
    no_failures()
    assert log_count("tool round") > t, "the model answered without taking a screenshot"
    wait(lambda: btn("Screenshot preview"), 5, "thumbnail of the tool's shot")
    time.sleep(1)
    say("page", body()[:800])
    shot("screenshot-tool")
    d.find_element(By.TAG_NAME, "body").send_keys(Keys.ESCAPE)
    time.sleep(1)
    n = log_count("llm ok")
    click("Take screenshot (screenshots on)")
    wait(lambda: log_count("llm ok") > n or log_count("llm failed"), 120, "llm ok after the button")
    no_failures()
    time.sleep(1)
    say("page", body()[:800])
    shot("screenshot-button")
    d.find_element(By.TAG_NAME, "body").send_keys(Keys.ESCAPE)
    time.sleep(1)
    click("Screenshot preview")
    click_text("Delete")
    wait(lambda: btn("Take screenshot (screenshots off)"), 5, "off after delete")


SCEN = {"typed": typed, "ptt": ptt, "vad": vad, "screenshot": screenshot}
results = {}
try:
    setup()
    for name in sys.argv[1:] or [k for k in SCEN if k != "screenshot"]:
        say("=== scenario", name)
        try:
            SCEN[name]()
            results[name] = "PASS"
        except Exception as e:
            traceback.print_exc()
            results[name] = f"FAIL: {e}"
            shot(f"fail-{name}")
            d.find_element(By.TAG_NAME, "body").send_keys(Keys.ESCAPE)
finally:
    say("RESULTS", json.dumps(results, indent=1))
    d.quit()
