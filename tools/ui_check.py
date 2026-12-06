#!/usr/bin/env python3
"""Drives the BUILT UI (dist/) in a real browser engine (Firefox, headless) against tools/ui_mock/mock-tauri.js and saves screenshots.
Verifies: model-folder re-link dialog, the File / Model / Help menus (model, quantization, CPU/GPU, folder, updates, about, exit), the red memory and
CPU/GPU warnings (+ disabled actions), the OUTPUT RULES (text / documents -> normal answer, radiology image -> structured report), every image format,
PDFs from different producers (text, scanner, damaged), the update notice, report dialog -> PDF with question + images, fake camera, theme, 'New Case'.
Needs: pip install selenium pillow pillow-heif reportlab
usage: ui_check.py [outdir]     env: FIREFOX, GECKODRIVER (optional paths)"""
import http.server, os, pathlib, shutil, socketserver, struct, sys, tempfile, threading, time, zlib
from selenium import webdriver
from selenium.webdriver.common.by import By
from selenium.webdriver.firefox.options import Options
from selenium.webdriver.firefox.service import Service
from selenium.webdriver.support.ui import WebDriverWait

ROOT = pathlib.Path(__file__).resolve().parent.parent
OUT = pathlib.Path(sys.argv[1] if len(sys.argv) > 1 else "/tmp/uishots"); OUT.mkdir(parents=True, exist_ok=True)
site = pathlib.Path(tempfile.mkdtemp(prefix="mg_ui_"))
shutil.copytree(ROOT / "dist", site, dirs_exist_ok=True); shutil.copy(ROOT / "tools/ui_mock/mock-tauri.js", site / "mock-tauri.js")
idx = (site / "index.html").read_text(); (site / "index.html").write_text(idx.replace("<head>", '<head><script src="/mock-tauri.js"></script>', 1))

class H(http.server.SimpleHTTPRequestHandler):
    def __init__(self, *a, **k): super().__init__(*a, directory=str(site), **k)
    def log_message(self, *a): pass
srv = socketserver.TCPServer(("127.0.0.1", 0), H); port = srv.server_address[1]; threading.Thread(target=srv.serve_forever, daemon=True).start()

import io
from PIL import Image, ImageDraw
import pillow_heif
pillow_heif.register_heif_opener()
from reportlab.pdfgen import canvas as rl_canvas
from selenium.webdriver.common.keys import Keys

files = pathlib.Path(tempfile.mkdtemp(prefix="mg_files_"))
# a chest-X-ray-like image: grayscale, dark background, brighter anatomy
xr = Image.new("L", (300, 300), 12); d = ImageDraw.Draw(xr)
for r, v in ((120, 60), (90, 110), (55, 170)): d.ellipse((150 - r, 150 - r, 150 + r, 150 + r), fill=v)
xr = xr.convert("RGB"); xr.save(files / "mammo.png")
col = Image.new("RGB", (64, 48), (200, 30, 30)); ImageDraw.Draw(col).rectangle((0, 0, 31, 47), fill=(20, 20, 200))
FORMATS = ["jpg", "jpeg", "png", "bmp", "gif", "webp", "tif", "tiff", "heic", "heif", "avif"]
for e in FORMATS: col.save(files / f"color.{e}", format="HEIF" if e == "heif" else None)
col.save(files / "color.ico", sizes=[(32, 32)])
(files / "color.svg").write_text('<svg xmlns="http://www.w3.org/2000/svg" width="64" height="48"><rect width="32" height="48" fill="#1414c8"/><rect x="32" width="32" height="48" fill="#c81e1e"/></svg>')
shutil.copy(files / "color.png", files / "photo.dat")                      # wrong extension
(files / "labs.csv").write_text("age,glucose\n" + "\n".join(f"{20 + i % 50},{80 + i % 90}" for i in range(400)))
(files / "bmi.csv").write_text("BMI,age,sex\n22.1,40,F\n23.0,41,M\n")       # starts with 'BM' like a BMP header
(files / "notes.txt").write_text("62-year-old woman, palpable right breast lump for 3 weeks.")
c = rl_canvas.Canvas(str(files / "text.pdf"))
for i, l in enumerate(["Laboratory report - patient 62F", "Glucose fasting 101 mg/dL (ref 70-99)", "HbA1c 5.9 % (ref < 5.7)", "Interpretation: impaired fasting glucose."]): c.drawString(72, 760 - i * 20, l)
c.save()
xr.resize((400, 400)).save(files / "scan.pdf")                                  # image-only PDF, like a scanner / CamScanner
raw = (files / "text.pdf").read_bytes(); i = raw.rindex(b"startxref")
(files / "damaged.pdf").write_bytes(raw[:i] + b"startxref\n999999\n%%EOF\n")  # broken cross-reference table
(files / "junk.bin").write_bytes(b"JUNK\n\n" + raw)                            # junk before %PDF, no .pdf extension
(files / "notpdf.pdf").write_bytes(b"this is not a pdf at all")

opts = Options(); opts.add_argument("-headless"); opts.binary_location = os.environ.get("FIREFOX", shutil.which("firefox") or "firefox")
opts.set_preference("media.navigator.streams.fake", True); opts.set_preference("media.navigator.permission.disabled", True)
drv = webdriver.Firefox(options=opts, service=Service(executable_path=os.environ.get("GECKODRIVER", shutil.which("geckodriver") or "geckodriver")))
drv.set_window_size(1240, 900)
results = []
def check(name, ok, detail=""):
    results.append(bool(ok)); print(("PASS  " if ok else "FAIL  ") + name + (f"  - {str(detail)[:160]}" if detail else ""))
def wait(fn, t=20, what=""):
    try: return WebDriverWait(drv, t, poll_frequency=0.2).until(lambda d: fn())
    except Exception: raise AssertionError(f"timeout: {what}")
def shot(n): drv.save_screenshot(str(OUT / f"{n}.png"))
js = lambda s, *a: drv.execute_script(s, *a)
def open_(qs): drv.get(f"http://127.0.0.1:{port}/index.html?{qs}"); time.sleep(0.9)
def text(sel):
    try: return drv.find_element(By.CSS_SELECTOR, sel).get_attribute("innerText") or ""
    except Exception: return ""
def menu(name):
    """Open a menu and wait until it is really shown. Idempotent: a menu that is already open (e.g. opened by the pointer arriving on its title) is left open
    instead of being clicked shut, and any other open menu is closed first by Escape."""
    dd = drv.find_element(By.ID, f"dd-{name}")
    if not dd.is_displayed():
        drv.find_element(By.TAG_NAME, "body").send_keys(Keys.ESCAPE)
        drv.find_element(By.CSS_SELECTOR, f".mb-btn[data-menu={name}]").click()
        wait(lambda: drv.find_element(By.ID, f"dd-{name}").is_displayed(), 5, f"{name} menu to open")
    time.sleep(0.1)
def item(act, arg=""):
    el = drv.find_element(By.CSS_SELECTOR, f'button.it[data-act="{act}"][data-arg="{arg}"]')
    js("arguments[0].scrollIntoView({block: 'nearest'})", el)
    return el
def pick(act, arg=""):
    """Click a menu item reliably: scroll it into view, then a real click; if the driver still refuses (overlapping layer), dispatch the click in the page."""
    el = item(act, arg)
    wait(lambda: el.is_displayed(), 5, f"menu item {act}/{arg} to be visible")
    try: el.click()
    except Exception: js("arguments[0].click()", el)
def hidden(el_id): return js("return document.getElementById(arguments[0]).hidden", el_id)
def attach(names):
    inp = drv.find_element(By.ID, "file"); js("arguments[0].hidden=false", inp)
    n0 = len(drv.find_elements(By.CSS_SELECTOR, "#chips .chip"))
    inp.send_keys("\n".join(str(files / n) for n in names))
    wait(lambda: len(drv.find_elements(By.CSS_SELECTOR, "#chips .chip")) >= n0 + len(names) and not drv.find_elements(By.CSS_SELECTOR, "#chips .chip.busy"), 30, f"chips for {names}")
def clear_chips(): js("document.querySelectorAll('#chips .chip button.rm').forEach(b => b.click())")
def chips(): return js("return [...document.querySelectorAll('#chips .chip')].map(c => ({t: c.innerText.replace(/\\n/g,' | '), img: !!c.querySelector('img'), err: !!c.querySelector('small.err')}))")
def send(txt=None):
    if txt: drv.find_element(By.ID, "input").send_keys(txt)
    n0 = len(drv.find_elements(By.CSS_SELECTOR, ".msg.assistant"))
    drv.find_element(By.ID, "send").click()
    wait(lambda: len(drv.find_elements(By.CSS_SELECTOR, ".msg.assistant")) > n0 and drv.find_elements(By.CSS_SELECTOR, ".msg.assistant:last-of-type .actions button"), 30, "answer finished"); time.sleep(0.2)
sys_plain = lambda: js("return window.__lastSystem.includes('do NOT write a medical report')")
cards = lambda: len(drv.find_elements(By.CSS_SELECTOR, ".sec"))

try:
    # ---- 1. missing / unusable model folder -> dialog with reason, then re-link
    open_("scenario=relink&present=4b8bit,4b16bit")
    wait(lambda: "Backend model files not found" in drv.find_element(By.ID, "gate-body").text, 15, "relink dialog")
    t = drv.find_element(By.ID, "gate-body").text
    check("re-link dialog: 'Backend model files not found'", True); check("dialog shows last path", "D:\\models-old" in t)
    check("dialog explains the precise reason (projector size mismatch)", "embedding size 2560" in t, t[-120:])
    check("folder browser button present", drv.find_element(By.ID, "g-pick").is_displayed()); shot("01-relink-dialog")
    drv.find_element(By.ID, "g-pick").click()
    wait(lambda: drv.find_element(By.ID, "gate").get_attribute("hidden") is not None, 15, "gate hidden after re-link")
    check("after re-link the model loads and chat unlocks", "MedGemma" in drv.find_element(By.ID, "badge").text, drv.find_element(By.ID, "badge").text)

    # ---- 2. menu bar (64 GB computer)
    open_("scenario=ready&ram=64&free=40&loaded=4b8bit"); wait(lambda: "MedGemma" in drv.find_element(By.ID, "badge").text, 15, "ready badge")
    check("menu bar: File / Model / Help", [b.text for b in drv.find_elements(By.CSS_SELECTOR, ".mb-btn")] == ["File", "Model", "Help"])
    check("offline/private indicator visible", "Offline" in drv.find_element(By.CSS_SELECTOR, ".pill.offline").text)
    menu("file"); t = text("#dd-file")
    check("File menu: New Case, Save Report as PDF, Exit", all(x in t for x in ("New Case", "Save Report as PDF", "Exit")), t.replace("\n", " | "))
    check("Save Report as PDF is disabled before the first answer", item("save-report").get_attribute("disabled") is not None)
    menu("model"); t = text("#dd-model")
    check("Model menu: Select Model (4B/27B), Select Quantization (8/16-bit), CPU/GPU, Change Model Folder",
          all(x in t for x in ("MedGemma 4B", "MedGemma 27B", "8-bit", "16-bit", "CPU", "GPU", "Change Model Folder")), t.replace("\n", " | ")[:300]); shot("02-model-menu")
    check("4B loaded, 40 GB free: 27B is disabled (needs 48 GB free, exact message) and 16-bit is disabled (unload first)", item("model", "27b").get_attribute("disabled") is not None and item("quant", "16bit").get_attribute("disabled") is not None and "At least 48 GB free RAM is required to load MedGemma 27B in 8-bit." in text("#dd-model"), text("#dd-model")[:250])
    pick("unload", "4b")
    wait(lambda: not hidden("gate") and "Model Selection" in text("#gate-body"), 10, "Model Selection dialog after unloading the last model")
    check("after unloading the LAST model the Model Selection dialog is shown (nothing connected)", "no model connected" in text("#badge").lower() and drv.find_element(By.ID, "send").get_attribute("disabled") is not None); shot("02a-model-selection")
    drv.find_element(By.CSS_SELECTOR, '#gate-body button[data-ms="load"][data-model="27b"][data-quant="8bit"]').click()
    wait(lambda: "27B" in drv.find_element(By.ID, "badge").text, 15, "27B loaded from the dialog")
    menu("model"); check("27B loaded in 8-bit: 16-bit is disabled with the unload-first reason", item("quant", "16bit").get_attribute("disabled") is not None and ("Unload it first" in text("#dd-model") or "Needs 96 GB" in text("#dd-model")) and drv.find_elements(By.CSS_SELECTOR, "#dd-model small"), text("#dd-model")[:200])
    check("minimum-memory table lists 12 / 24 / 64 / 96 GB", all(x in text("#dd-model") for x in ("12 GB", "24 GB", "64 GB", "96 GB")))
    drv.find_element(By.TAG_NAME, "body").send_keys(Keys.ESCAPE)
    menu("help"); t = text("#dd-help"); check("Help menu: Check for Updates, About Clinora", "Check for Updates" in t and "About Clinora" in t)
    pick("about"); time.sleep(0.3); check("About Clinora shows version and the offline note", "1.1.0" in text("#info-body") and "offline" in text("#info-body").lower()); shot("02b-about")
    drv.find_element(By.CSS_SELECTOR, "#info-btns button").click()

    # ---- 2b. TWO models: Model Selection dialog, Model Selection control (only when both are available), independent precisions, unload rules, MedGemma-only warning
    ONLY = "Only medgemma 27 or 4 Billion multimodal in 8 or 16 bit loaded or connected to this app, not other model."
    msel_visible = lambda: not hidden("msel-wrap")
    def msel_open():
        if js("return document.getElementById('msel-pop').hidden"): drv.find_element(By.ID, "msel").click(); time.sleep(0.2)
    def ms_btn(where, kind, model, quant=None):
        sel = f'{where} button[data-ms="{kind}"][data-model="{model}"]' + (f'[data-quant="{quant}"]' if quant else "")
        return drv.find_element(By.CSS_SELECTOR, sel)
    st_ = lambda: js("return window.__base()")
    open_("scenario=ready&ram=128")
    check("both models present + nothing remembered: Model Selection dialog until a model is selected", not hidden("gate") and "Model Selection" in text("#gate-body") and "no model connected" in text("#badge").lower() and not msel_visible(), text("#badge"))
    check("dialog offers 8-bit and 16-bit for both models", len(drv.find_elements(By.CSS_SELECTOR, '#gate-body button[data-ms="load"]')) == 4)
    ms_btn("#gate-body", "load", "27b", "8bit").click(); wait(lambda: "27B" in drv.find_element(By.ID, "badge").text and hidden("gate"), 15, "27B loaded")
    check("the Model Selection control appears once both models are available", msel_visible()); shot("02c-msel-control")
    msel_open(); t = text("#msel-pop")
    check("27B loaded 8-bit: 'Load 16-bit' for 27B is disabled with 'unload it first'", ms_btn("#msel-pop", "load", "27b", "16bit").get_attribute("disabled") is not None and "Unload it first" in t, t.replace("\n", " | ")[:200])
    ms_btn("#msel-pop", "load", "4b", "16bit").click(); wait(lambda: len(st_()["loaded"]) == 2 and st_()["state"] == "ready", 15, "4B 16-bit loaded next to 27B 8-bit")
    check("27B 8-bit and 4B 16-bit are loaded together (independent precisions)", {(l["model"], l["quant"]) for l in st_()["loaded"]} == {("27b", "8bit"), ("4b", "16bit")} and "+1 loaded" in text("#badge"), text("#badge"))
    msel_open(); ms_btn("#msel-pop", "use", "27b").click(); time.sleep(0.4); check("'Use' switches the active model without loading anything", st_()["active"] == "27b")
    msel_open(); ms_btn("#msel-pop", "unload", "27b").click(); time.sleep(0.4); check("unloading 27B keeps 4B loaded and active", len(st_()["loaded"]) == 1 and st_()["active"] == "4b")
    drv.find_element(By.TAG_NAME, "body").send_keys(Keys.ESCAPE); menu("model")
    check("4B is loaded in 16-bit: switching to 8-bit directly is refused (disabled, unload first)", item("quant", "8bit").get_attribute("disabled") is not None and "Unload it first" in text("#dd-model"))
    pick("unload", "4b"); wait(lambda: not hidden("gate") and "Model Selection" in text("#gate-body"), 10, "dialog again")
    check("unloading the last model brings the Model Selection dialog back", drv.find_element(By.ID, "send").get_attribute("disabled") is not None)
    ms_btn("#gate-body", "load", "4b", "8bit").click(); wait(lambda: hidden("gate") and "4B" in text("#badge"), 15, "4B 8-bit")
    open_("scenario=ready&ram=64&present=4b8bit,4b16bit")
    check("only one model family present: it loads by itself and there is NO Model Selection control", hidden("gate") and "4B" in text("#badge") and not msel_visible(), text("#badge"))
    def free_case(qs, model, quant, msg):
        open_("scenario=ready&" + qs); msel_open(); b_ = ms_btn("#msel-pop", "load", model, quant)
        return (b_.get_attribute("disabled") is not None and msg in text("#msel-pop") and bool(drv.find_elements(By.CSS_SELECTOR, "#msel-pop small.red"))) if msg else b_.get_attribute("disabled") is None
    check("27B loaded, 11 GB free: 4B 8-bit refused - 'At least 12 GB free RAM is required to load MedGemma 4B in 8-bit.'", free_case("ram=128&free=11&loaded=27b8bit", "4b", "8bit", "At least 12 GB free RAM is required to load MedGemma 4B in 8-bit."))
    check("27B loaded, 15 GB free: 4B 16-bit refused - 'At least 16 GB free RAM is required to load MedGemma 4B in 16-bit.'", free_case("ram=128&free=15&loaded=27b8bit", "4b", "16bit", "At least 16 GB free RAM is required to load MedGemma 4B in 16-bit."))
    check("27B loaded, 15 GB free: 4B 8-bit (12 GB) can be loaded", free_case("ram=128&free=15&loaded=27b8bit", "4b", "8bit", None))
    check("4B loaded, 47 GB free: 27B 8-bit refused - 'At least 48 GB free RAM is required to load MedGemma 27B in 8-bit.'", free_case("ram=128&free=47&loaded=4b8bit", "27b", "8bit", "At least 48 GB free RAM is required to load MedGemma 27B in 8-bit."))
    check("4B loaded, 63 GB free: 27B 16-bit refused - 'At least 64 GB free RAM is required to load MedGemma 27B in 16-bit.'", free_case("ram=128&free=63&loaded=4b8bit", "27b", "16bit", "At least 64 GB free RAM is required to load MedGemma 27B in 16-bit."))
    check("4B loaded, 64 GB free: 27B 16-bit can be loaded", free_case("ram=128&free=64&loaded=4b8bit", "27b", "16bit", None))
    open_("scenario=ready&ram=128&free=0"); check("the FIRST model is never checked against free RAM (0 GB free)", drv.find_element(By.CSS_SELECTOR, '#gate-body button[data-ms="load"][data-model="27b"][data-quant="8bit"]').get_attribute("disabled") is None)
    open_("scenario=ready&ram=64&loaded=4b8bit&foreign=1")
    check("another AI model in the folder: the EXACT red warning and its file name", ONLY in text("#warn") and "llama-3-8b" in text("#warn"), text("#warn")); shot("02d-only-medgemma")
    open_("scenario=relink&pick=foreign"); drv.find_element(By.ID, "g-pick").click(); time.sleep(0.5)
    check("choosing a folder that holds another AI model shows the exact warning", ONLY in text("#gate-err"), text("#gate-err"))

    # ---- 3. red hardware / memory warnings
    open_("scenario=ready&ram=16&loaded=4b8bit"); menu("model")
    check("16 GB: 27B disabled ('Needs 64 GB'); 4B 16-bit disabled because 4B is loaded in 8-bit (unload first)", item("model", "27b").get_attribute("disabled") is not None and item("quant", "16bit").get_attribute("disabled") is not None and "Needs 64 GB" in text("#dd-model") and "Unload it first" in text("#dd-model")); shot("03-memory-menu")
    drv.find_element(By.TAG_NAME, "body").send_keys(Keys.ESCAPE)
    open_("scenario=ready&ram=8&loaded=4b8bit")
    check("8 GB: red warning 'needs at least 12 GB' and sending disabled", "needs at least 12 GB" in text("#warn") and drv.find_element(By.ID, "send").get_attribute("disabled") is not None, text("#warn")); shot("03b-red-warning")
    check("a failed requirement is a warning, not a dead end (no blocking dialog)", hidden("gate"))
    open_("scenario=ready&ram=64&gpu=0&loaded=4b8bit"); menu("model")
    check("no GPU: 'GPU is not available in Current System' in red, GPU item disabled", "GPU is not available in Current System" in text("#dd-model") and item("compute", "gpu").get_attribute("disabled") is not None)
    drv.find_element(By.TAG_NAME, "body").send_keys(Keys.ESCAPE)
    open_("scenario=ready&ram=64&cpu=0&loaded=4b8bit")
    check("no CPU: red banner 'CPU is not available in Current System'", "CPU is not available in Current System" in text("#warn"), text("#warn")); shot("03c-no-cpu")

    # ---- 4. OUTPUT RULES
    open_("scenario=ready&ram=64&loaded=4b8bit"); wait(lambda: "MedGemma" in drv.find_element(By.ID, "badge").text, 15, "ready")
    drv.find_elements(By.CSS_SELECTOR, ".starter")[2].click(); drv.find_element(By.ID, "input").clear()
    send("What does a fasting glucose of 101 mean?")
    check("RULE 1 text only: normal direct answer (plain prompt, no report cards)", sys_plain() and cards() == 0 and "prediabetes" in text(".msg.assistant"), text(".msg.assistant")[:100]); shot("04-plain-answer")
    js("window.__forceStructured = true"); send("Interpret HbA1c 5.9")
    check("a model that writes a report anyway is still displayed as a normal answer", cards() == 0); js("window.__forceStructured = false")
    attach(["text.pdf", "bmi.csv"]); cs = chips()
    check("PDF (text) + CSV attach, no warnings, no radiology toggle", len(cs) == 2 and not any(c["err"] for c in cs) and not drv.find_elements(By.CSS_SELECTOR, "#chips .rad"), cs)
    send("Summarize the labs"); body = js("return window.__lastBody")
    check("RULE 2/3 documents (+text): plain prompt, PDF text and CSV data sent, no report", sys_plain() and "Glucose fasting 101" in body and "BMI" in body and cards() == 0)
    attach(["scan.pdf"]); cs = chips()
    check("scanned (image-only) PDF becomes page images", len(cs) == 1 and cs[0]["img"] and not cs[0]["err"], cs); send("What does this scan show?")
    check("RULE 2: a scanned PDF is a document, not radiology (plain)", sys_plain() and cards() == 0 and "image_url" in js("return window.__lastBody"))
    attach(["mammo.png", "text.pdf"])
    check("a dark grayscale image is flagged 'Radiology ✓' on its chip", "Radiology ✓" in text("#chips"), text("#chips")); shot("04b-radiology-chip")
    send("Please review"); check("RULE 4 radiology image: report prompt + Findings / Impression / Recommendations cards", js("return window.__lastSystem.includes('## Findings')") and all(drv.find_elements(By.CSS_SELECTOR, f".sec.{c}") for c in ("find", "imp", "rec")) and cards() == 3); shot("04c-report-cards")
    check("ordered Impression list kept", len(drv.find_elements(By.CSS_SELECTOR, ".sec.imp ol li")) == 2)
    check("Copy + report buttons under the answer; measured tok/s shown", any(b.text.strip() == "Copy" for b in drv.find_elements(By.CSS_SELECTOR, ".msg.assistant:last-of-type .actions button")) and "tok/s measured" in text(".msg.assistant:last-of-type .actions"))
    attach(["mammo.png"]); drv.find_element(By.CSS_SELECTOR, "#chips .rad").click(); time.sleep(0.2)
    check("toggling the chip to 'Not radiology' changes the answer to plain", "Not radiology" in text("#chips")); send("just describe it"); check("... answer is plain", sys_plain()); clear_chips()
    attach(["color.png"]); check("a colour image is not guessed as radiology", "Not radiology" in text("#chips")); clear_chips()

    # ---- 5. report dialog -> PDF with the question + images (File > Save Report as PDF)
    menu("file"); check("Save Report as PDF enabled after an answer", item("save-report").get_attribute("disabled") is None); pick("save-report")
    wait(lambda: not hidden("case"), 5, "case dialog")
    for i, v in (("c-name", "Test Patient"), ("c-id", "MRN-77"), ("c-age", "62 / F"), ("c-doc", "Dr Demo")): drv.find_element(By.ID, i).send_keys(v)
    shot("05-report-dialog"); drv.find_element(By.ID, "case-save").click()
    wait(lambda: js("return window.__saved") is not None, 30, "save_report call")
    sv = js("return window.__saved"); check("report PDF built in the browser engine and sent to the native save command", sv["head"].startswith("%PDF") and sv["bytes"] > 2000, sv)
    wait(lambda: hidden("case"), 15, "report dialog closes itself after saving")

    # ---- 6. every image format + PDFs from different producers
    open_("scenario=ready&ram=64&loaded=4b8bit"); wait(lambda: "MedGemma" in drv.find_element(By.ID, "badge").text, 15, "ready")
    for n in [f"color.{e}" for e in FORMATS] + ["color.svg", "color.ico", "photo.dat"]:
        attach([n]); c = chips()[0]; check(f"image format {n}", c["img"] and not c["err"], c["t"]); clear_chips()
    for n, what, okf in (("damaged.pdf", "PDF with a damaged cross-reference table is repaired", lambda c: not c["err"]),
                         ("junk.bin", "PDF with junk before the header and a wrong extension is recognised", lambda c: "PDF" in c["t"] and not c["err"]),
                         ("notpdf.pdf", "a .pdf that is not a PDF gives a clear message", lambda c: c["err"] and ("not a valid PDF" in c["t"] or "damaged" in c["t"])),
                         ("bmi.csv", "a CSV starting with 'BM' is a CSV, not a BMP", lambda c: not c["img"] and not c["err"] and "CSV" in c["t"].upper())):
        attach([n]); c = chips()[0]; check(what, okf(c), c["t"]); clear_chips()
    attach(["labs.csv", "notes.txt", "mammo.png"]); chips_t = drv.find_element(By.ID, "chips").text
    check("CSV, TXT and PNG attach as chips (PNG with thumbnail)", all(n in chips_t for n in ("labs.csv", "notes.txt", "mammo.png")) and drv.find_elements(By.CSS_SELECTOR, "#chips img"), chips_t.replace("\n", " ")); clear_chips()
    drv.find_element(By.ID, "plus").click(); drv.find_element(By.ID, "m-cam").click()
    try:
        wait(lambda: bool(js("return document.getElementById('video').videoWidth > 0 && !document.getElementById('cam-shot').disabled")), 20, "camera frames + capture button enabled")
        shot("06-camera"); drv.find_element(By.ID, "cam-shot").click()
        wait(lambda: "camera-" in drv.find_element(By.ID, "chips").text, 15, "camera chip"); check("camera: capture attaches a photo chip", True)
        wait(lambda: drv.find_element(By.ID, "cam").get_attribute("hidden") is not None, 5, "camera dialog closes"); check("camera: dialog closes after capture", True)
    except AssertionError as e:
        check("camera: capture attaches a photo chip", False, e); js("document.getElementById('cam').hidden=true")

    # ---- 7. updates
    open_("scenario=ready&update=bar&loaded=4b8bit"); wait(lambda: not hidden("update"), 10, "update notice")
    check("in-app notice: new version available", "1.2.0" in text("#update"), text("#update")); shot("07-update-notice")
    drv.find_element(By.ID, "up-go").click(); time.sleep(0.3)
    check("notice details: release notes and the file for this computer", "Faster PDF reading" in text("#info-body") and "Clinora_1.2.0_amd64.deb" in text("#info-body"))
    drv.find_elements(By.CSS_SELECTOR, "#info-btns button")[-1].click(); time.sleep(0.3)
    check("'Open download page' asks the shell to open the release URL", js("return window.__opened") == "https://github.com/NoumanAsghar3000/Clinora-Desktop/releases/tag/v1.2.0")
    drv.find_element(By.ID, "up-no").click(); check("Dismiss hides the notice", hidden("update"))
    for qs, want in (("update=none", "up to date"), ("update=err", "Could not reach GitHub"), ("update=yes", "1.2.0")):
        open_("scenario=ready&loaded=4b8bit&" + qs); menu("help"); pick("check-updates"); time.sleep(0.6); check(f"Help > Check for Updates ({qs})", want.lower() in text("#info").lower(), text("#info")[:120]); drv.find_element(By.CSS_SELECTOR, "#info-btns button").click()

    # ---- 8. theme, New Case, Exit
    open_("scenario=ready&ram=64&loaded=4b8bit"); wait(lambda: "MedGemma" in drv.find_element(By.ID, "badge").text, 15, "ready")
    drv.find_element(By.ID, "theme").click(); time.sleep(0.3)
    check("theme toggle switches theme", js("return document.documentElement.dataset.theme") in ("dark", "light")); shot("08-theme")
    drv.find_element(By.ID, "input").send_keys("hello"); send(); menu("file"); pick("new-case"); time.sleep(0.4)
    check("File > New Case clears the conversation and restores the welcome screen", not drv.find_elements(By.CSS_SELECTOR, ".msg") and drv.find_elements(By.ID, "empty") and not drv.find_elements(By.CSS_SELECTOR, "#chips .chip"))
    menu("file"); pick("exit"); time.sleep(0.3); check("File > Exit calls the shell's exit command", js("return window.__exited") is True)
finally:
    drv.quit(); srv.shutdown()
print(f"\n{sum(results)}/{len(results)} UI checks passed; screenshots in {OUT}")
sys.exit(0 if all(results) else 1)
