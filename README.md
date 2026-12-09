# Clinora - installable Windows + Linux app (MedGemma 27B / 4B multimodal)

Fully offline medical chat + report app: Tauri 2 (Rust) shell, vanilla TypeScript UI, llama.cpp `llama-server` (pinned **b12244**), Inno Setup installer (Windows) and AppImage / .deb / .rpm packages (Linux) built by GitHub Actions.
**You download the model files from Hugging Face yourself and point the app at the folder. The app never downloads anything.**

```
crates/mg-core/    hardware detection (Windows + Linux), GGUF header validator, model/precision selection + memory requirement table, backend supervisor, loopback client   (Rust, shared)
crates/mg-probe/   CLI used by the installer wizard AND by you:  mg-probe doctor --dir <models folder>
src-tauri/         native shell: config, model-folder recovery, chat proxy, memory modes, Model menu commands, update notice (update.rs), "Save PDF"
src/               UI: File / Model / Help menus, chat, + menu (files/camera), pdf.js / mammoth / UTIF / libheif / libaom, CSV summary, output-mode rules, structured report + PDF (pdf-lib)
installer/         medgemma.iss      tools/  e2e_webview.mjs, drive_wizard.ps1, verify_install.ps1, stage_engines.py, stage_engines_linux.py, sign_linux.sh, new_linux_gpg_key.sh, linux_smoke.sh, offline_audit.py, make_tiny_gemma3.py
.github/workflows/build.yml
```

## 1. Prepare your model folder

The official bases `google/medgemma-27b-it` and `google/medgemma-4b-it` are **gated** (accept the Health AI Developer Foundations terms) and are safetensors - this app needs **GGUF** files, so use one of the public GGUF repositories below.
Install the downloader once: `pip install -U "huggingface_hub[cli]"` (log in with `huggingface-cli login` if a repo asks for the terms).

**Required layout** (the `27b` and `4b` folder names matter - several repos call the vision file just `mmproj-F16.gguf`, so the family is read from the nearest folder name *and* verified from the file headers):
```
models\
  27b\   medgemma-27b-it-Q8_0.gguf   (8-bit and/or 16-bit files: Q8_0 / Q8_K_XL / F16 / BF16; both may sit side by side)
         mmproj-F16.gguf            (or mmproj-BF16.gguf / mmproj-MedGemma-27B-IT-F16.gguf / ...)
  4b\    medgemma-4b-it-Q8_0.gguf     (8-bit and/or 16-bit; Q4/Q5/Q6 files are ignored)
         mmproj-*.gguf
```
Point the installer / app at the `models` folder (it also works if you point it at `27b` or `4b` alone).

**A. Unsloth 27B (primary target)** - single files, no splits:
```
huggingface-cli download unsloth/medgemma-27b-it-GGUF --include "medgemma-27b-it-Q8_0.gguf" "mmproj-F16.gguf" --local-dir D:\models\27b

```
Q8_0 = 28.7 GB; `mmproj-F16.gguf` and `mmproj-BF16.gguf` = 858 MB each (verified from the repository listing).

**B. Unsloth 4B** - Q8_0 4.13 GB (8-bit), BF16 / F16 ~7.8 GB (16-bit):
```
huggingface-cli download unsloth/medgemma-4b-it-GGUF --include "medgemma-4b-it-Q8_0.gguf" "mmproj-*F16*.gguf" --local-dir D:\models\4b
```
(The 4B repo's exact vision-file name could not be read here; the `mmproj-*F16*` pattern matches `mmproj-F16.gguf` / `mmproj-BF16.gguf`-style names - run `doctor` afterwards.)

**C. Alternative clean 27B pair (`unofficial-jona`; names as given in your brief - not independently verified by me):**
```
huggingface-cli download unofficial-jona/MedGemma-27B-IT-GGUF --include "MedGemma-27B-IT-Q8_0.gguf" "mmproj-MedGemma-27B-IT-F16.gguf" --local-dir D:\models\27b
```
**D. bartowski (27B)** uses `google_medgemma-27b-it-<quant>.gguf` and `mmproj-google_medgemma-27b-it-bf16.gguf`; 4B vision file `mmproj-google_medgemma-4b-it-f16.gguf`.
Some of its large quantizations are **split** (`...-00001-of-0000N.gguf`): split files are rejected with an explanation - use the single-file Unsloth quantization instead.

**E. kelkalot 4B, 8-bit pair** (`kelkalot/medgemma-4b-it-GGUF`): `medgemma-4b-it-Q8_0.gguf` (4.13 GB) + `mmproj-medgemma-4b-it-Q8_0.gguf` (591 MB):
```
huggingface-cli download kelkalot/medgemma-4b-it-GGUF --include "medgemma-4b-it-Q8_0.gguf" "mmproj-medgemma-4b-it-Q8_0.gguf" --local-dir D:\models\4b
```
**F. mradermacher 27B** (`mradermacher/medgemma-27b-multimodal-GGUF`, a community re-merge of MedGemma 27B multimodal): `Q8_0` = 28.8 GB, vision files `mmproj-Q8_0` (0.7 GB) and `mmproj-f16` (1.0 GB). The repo names its static quantizations `<model>.<quant>.gguf` and `<model>.mmproj-<quant>.gguf`; use the file picker on the repo's *Files* tab for the exact names, then:
```
huggingface-cli download mradermacher/medgemma-27b-multimodal-GGUF --include "*.Q8_0.gguf" "*mmproj-f16.gguf" --local-dir D:\models\27b
```

### Your own fine-tuned models (8-bit or 16-bit) - e.g. a mammography fine-tune
The app accepts **any correctly paired Gemma-3 multimodal GGUF + mmproj**, whatever the file names, because it decides from the file *contents*:
1. Put the fine-tuned **27B** files in `models\27b\` and the **4B** files in `models\4b\`. File names are free (`mammo-27b-ft-Q8_0.gguf`, `mammo-27b-ft-f16.gguf`, `mmproj-mammo-27b-ft-F16.gguf` ...). Several precisions can sit side by side; the app offers exactly the four choices **4B / 27B x 8-bit / 16-bit** (section 2) and you pick one in the Model menu. Other quantizations (Q4, Q5, ...) in the folder are ignored.
2. Each model needs **its own projector from the same fine-tune** (the projector's output width must equal the model width: 27B = 5376, 4B = 2560). A 4B projector next to a 27B model is rejected with a precise message; a flat folder is also fine - the pairing is then made by width.
3. The model must be `gemma3` architecture (62 layers for 27B, 34 for 4B). Fine-tunes keep this. The only soft warning you may see is "the model is named 'x', not MedGemma", which is informational for your own model.
4. 16-bit means F16/BF16 files: ~54 GB for 27B (it needs 96 GB of installed memory, see section 2; 4B in 16-bit is ~8 GB and needs 24 GB). Use Q8_0 (28.7 GB, 64 GB of memory) for 27B on most PCs.
5. Converting from your merged Hugging Face checkpoint (needs a llama.cpp checkout and `llama-quantize`; run on your training PC):
```
python tools\prepare_models.py convert --hf-dir C:\ft\mammo-27b-merged --size 27b --prefix mammo-27b-ft --quants Q8_0,F16 --out D:\models\27b --llama-cpp C:\llama.cpp
python tools\prepare_models.py convert --hf-dir C:\ft\mammo-4b-merged  --size 4b  --prefix mammo-4b-ft  --quants Q8_0,F16 --out D:\models\4b  --llama-cpp C:\llama.cpp
```
(this runs llama.cpp's `convert_hf_to_gguf.py` for the model and with `--mmproj` for the projector, then `llama-quantize`). **Model files stay on your disk/USB; nothing is ever uploaded and no model file is part of this repository** (`*.gguf` is git-ignored; the only `.gguf` files in the repo are eight tiny (<0.4 MB) test fixtures, allowed explicitly in `.gitignore`).
Then check everything with `mg-probe.exe doctor --dir D:\models`.

**Names that are accepted** (all unit-tested, including the kelkalot / mradermacher styles above and any name for your own files when the headers are right): `medgemma-27b-it-Q8_0|Q6_K|Q5_K_M|Q4_K_M.gguf`, `...-UD-Q4_K_XL|UD-Q8_K_XL|UD-IQ2_M|UD-Q2_K_XL.gguf`, `MedGemma-27B-IT-Q4_K_M.gguf`, `google_medgemma-27b-it-*.gguf`, the same for 4B, and vision files
`mmproj-F16.gguf`, `mmproj-BF16.gguf`, `mmproj-MedGemma-27B-IT-F16.gguf`, `mmproj-google_medgemma-27b-it-bf16.gguf`, `mmproj-google_medgemma-4b-it-f16.gguf`, `mmproj-model-F16.gguf`, `medgemma-4b-it-mmproj-f16.gguf`, `mmproj-medgemma-4b-it-Q8_0.gguf`, `medgemma-4b-it.mmproj-Q8_0.gguf`, `medgemma-4b-it.F16-mmproj.gguf`. Text-only `medgemma-27b-text-it` files are ignored.

**The validator reads the real GGUF headers** (a few MB per file, never the weights) and rejects bad files with a precise message:

| Check | Source in the file | Result |
|---|---|---|
| architecture is `gemma3` | `general.architecture` | else error "this is not a Gemma 3 model" |
| layer count vs folder/name (27B = 62, 4B = 34) | `<arch>.block_count` | error when a 27B file sits in the 4B folder (or vice versa) |
| quantization | `general.file_type` (name used first) | shown in the UI / `doctor` |
| vision file is a projector | `general.architecture == clip` | else error |
| projector type | `clip.projector_type` must be `gemma3` | else error (e.g. `qwen2vl`) |
| projector output size vs model width (27B 5376, 4B 2560) | `clip.vision.projection_dim` vs `<arch>.embedding_length` | **error when both are Gemma-3 widths and differ** (4B mmproj with the 27B model); other values only warn |
| plain (non-Med) Gemma 3 | `general.name` | warning |
| split GGUF part | file name | error with advice |

Run **`mg-probe.exe doctor --dir D:\models`** (installed to `<install folder>\tools\`) to see every file, every problem and, for each of the four choices, whether the folder has it and whether this PC meets its memory requirement. The same reasons appear in the app's "Backend model files not found" dialog.

## 2. Choosing the model and precision (no automatic choice) + memory requirements

**You choose; nothing is chosen from free RAM any more.** The old behaviour ("the model is automatically quantized according to the available / installed RAM minus 1 GB", with speed estimates, a "very slow" dialog and an *Automatic* entry) was removed completely. The Model menu offers the four combinations and the app only checks them against this fixed table of **installed** memory:

| Model | Precision | Minimum installed memory |
|---|---|---|
| MedGemma 27B | 8-bit (Q8_0 / Q8_K_XL) | **64 GB** |
| MedGemma 27B | 16-bit (F16 / BF16) | **96 GB** |
| MedGemma 4B | 8-bit (Q8_0 / Q8_K_XL) | **12 GB** |
| MedGemma 4B | 16-bit (F16 / BF16) | **24 GB** |

* A choice that does not meet its requirement is **disabled** in the menu with the reason in red ("Needs 64 GB of memory ...; this computer has 16 GB"). If the *current* choice does not meet it (e.g. the settings come from a bigger PC) a **red warning banner** is shown, the engine is **not started**, sending is disabled and the window stays usable so you can pick something else.
* **CPU / GPU**: if the chosen processor is not available the red banner says exactly **"CPU is not available in Current System"** / **"GPU is not available in Current System"**; that entry is disabled in the menu with the same red text. There is no silent fallback to the other processor. GPU = a Vulkan GPU with at least 2 GB of video memory *and* the GPU engine in the package.
* Which memory is compared: the **installed** RAM (Windows: `GetPhysicallyInstalledSystemMemory`; Linux: `/proc/meminfo` MemTotal rounded up to the nearest standard module size, because the kernel reports ~94-99 % of what is installed). The same table is used by the app, the installer page and `mg-probe`, for CPU and GPU alike.
* **Both models at once.** MedGemma 27B and 4B can be loaded **together**, each in its own precision (for example 27B 8-bit next to 4B 16-bit), independent of the CPU/GPU choice. Two engines run, one per model; the chat talks to the **active** one.
* **Second-model free-RAM warning** (Windows and Linux). Only when **one model is already loaded** and you try to load the **other** one, the **free** RAM (Windows: available physical memory; Linux: `MemAvailable`, measured at that moment) must cover it, otherwise the red text is shown and the load is blocked: with **27B loaded**, MedGemma **4B 8-bit** needs **12 GB** free ("At least 12 GB free RAM is required to load MedGemma 4B in 8-bit.") and **4B 16-bit** needs **16 GB** ("At least 16 GB free RAM is required to load MedGemma 4B in 16-bit."); with **4B loaded**, MedGemma **27B 8-bit** needs **48 GB** ("At least 48 GB free RAM is required to load MedGemma 27B in 8-bit.") and **27B 16-bit** needs **64 GB** ("At least 64 GB free RAM is required to load MedGemma 27B in 16-bit."). The first model is never checked against free RAM (it uses the installed-memory table above), and a model that was unloaded to free memory does not count as loaded. The menus refresh the figures when they open, and the check is made again by the native shell when you load (so a stale window cannot bypass it).
* **Unload before switching precision.** A model loaded in 8-bit is never switched to 16-bit directly (nor the other way round): *Unload* it first, then load the other precision. *Unload* exists for each loaded model (and *Unload all*); it stops the engine and gives the memory back.
* **Model Selection.** When **both** 27B and 4B are present in the folder a **Model Selection** control appears in the chat window (choose which loaded model answers, load or unload the other). When nothing is connected - first start with both models present and nothing remembered, or after unloading the last model - a **Model Selection dialog** is shown and stays until you select a model. With only one model in the folder it loads by itself and there is no such control. What was loaded is loaded again at the next start (an explicit unload of everything forgets it).
* The processor (CPU/GPU) chosen in the Model menu applies to the **next** load; a loaded model keeps the processor it was loaded on (unload it and load it again to move it).
* **MedGemma only.** The app loads and connects **only MedGemma 27B and 4B multimodal models in 8-bit or 16-bit**. A file is accepted by its GGUF **header**: Gemma-3 architecture with the real 27B (62 layers / 5376 wide) or 4B (34 layers / 2560 wide) geometry, so **fine-tuned and self-trained MedGemma models of any file size and name work**; its vision projector must be a Gemma-3 projector. Any other model (another architecture, another Gemma-3 size such as 1B or 12B, a text/other projector) is refused - never loaded, never started, never connected - and the app shows exactly: **"Only medgemma 27 or 4 Billion multimodal in 8 or 16 bit loaded or connected to this app, not other model."** (red banner, folder dialog, `mg-probe`, installer page), with the offending file names. The header is read again right before an engine is started. One deliberate exception for CI: a Gemma-3 file with *non-standard* geometry is accepted only when its name claims MedGemma 27B / 4B (the tiny test model); the other Gemma-3 sizes are rejected whatever they are called. A 4B without its projector still loads (text-only, flagged); a 27B without one is refused.
* **GPU memory:** with the GPU chosen, the dedicated video memory is also compared with the size of the model files. If the GPU is smaller, a red warning explains that part of the model runs from system RAM (slower); it does not block, because llama.cpp offloads as many layers as fit.
* Memory modes (keep loaded / free RAM after 5 min idle (default) / free RAM after every answer) are unchanged. Large models are slow on small machines: the 27B is dense (every weight is read for every token).

## 3. What was deleted with the old feature

`crates/mg-core/src/plan.rs` (RAM / bandwidth / speed estimator and the "RAM minus 1 GB" budget), `crates/mg-core/src/bench.rs` (bandwidth benchmark), and in the code: `HEADROOM`, `choose()`, `Machine`, the tokens-per-second verdicts and the `Automatic (recommended)` / forced-slow dialog and banner (`#variant`, `#force`, `#compute` header controls, `list_variants` / `choose_variant` commands). Nothing else needed deleting: no folders were removed.

## 4. Installer (professional behaviour)

Inno Setup 6.3, built in CI as **two installers**: slim (needs WebView2 already present, never checks online) and **-with-WebView2** (bundles Microsoft's offline Evergreen runtime for clean Windows 10 / LTSC / Superlite).
* Wizard: destination (default `C:\Program Files\Clinora`; an existing installation keeps its folder) -> processor page (CPU/GPU, live probe) -> model-folder page. GPU selected but unavailable -> bold red **"GPU is not available currently in this system"** on the same page, **Next disabled**, no message box. < 4 GB installed RAM -> options disabled, red text, Next disabled. Model page lists the four choices (4B / 27B x 8-bit / 16-bit) with "found / not in this folder" and whether this PC meets each memory requirement (red when none does); unusable folders show the exact reason, and the folder is analysed again when **Next** is pressed (a USB drive may have been removed meanwhile). The *Ready to install* page lists the processor and model folder. Paths with accents or non-Latin letters work.
* **Start Menu group** (app + Uninstall), **optional Desktop shortcut**, registered in **Apps & features** (name, version, publisher, icon, uninstaller).
* **Silent**: `/VERYSILENT /SUPPRESSMSGBOXES /NORESTART /DIR="C:\Program Files\Clinora" /TASKS=desktopicon /COMPUTE=cpu|gpu /MODELDIR=D:\models [/COPYMODEL=1] [/LOG=setup.log]`. No internet during install or uninstall.
  * `/COMPUTE=gpu` without a usable GPU (Vulkan, >= 2 GB VRAM), a `/COMPUTE` value other than `cpu`/`gpu`, less than 4 GB RAM, or a `/MODELDIR` folder that does not exist: setup **refuses before changing anything** (exit code 1; the reason is in the `/LOG`). A model folder that exists but holds no usable model is accepted (the app then explains it at first launch).
  * `/COPYMODEL=1` copies the model files found (every usable variant with its projector) into the install folder (free disk space is checked first; a failed copy is deleted again and the files are used in place).
* **Re-running the installer / upgrade**: same AppId -> installs in place, detects the previous version (logged), closes a running copy first, removes the old engine/tool files so no stale DLLs survive. The previous installation's processor and model folder are the **defaults** of the wizard and of a silent run (a silent upgrade never resets them; options given on the command line win). The new choices replace the app's saved settings, so changing CPU/GPU or the model folder by running setup again takes effect. Choosing a **different** folder removes the old installation first, so no unregistered copy is left behind.
* **Renamed from "MedGemma Offline"**: the application is now called **Clinora**. Internal identifiers are unchanged on purpose (`com.nouman.medgemma.offline` data folder, `medgemma-offline.exe`, the installer's AppId), so an upgrade replaces the old installation in place and keeps the user's settings. It also removes the Start Menu folder, desktop shortcut and firewall rule that carried the old name, and Apps & features shows the new name. "MedGemma" still names the **model family** (27B / 4B) everywhere the app talks about the model.
* **Security**: only **SYSTEM and Administrators** have full control of the install folder (standard users: read/execute), so nobody can swap `medgemma-offline.exe` or the engine for code that runs under another account. The inference engine (`llama-server.exe`, CPU and Vulkan) gets an **outbound-block Windows Firewall rule** named `Clinora engine (no network)` (loopback is not filtered by the firewall, so the app still reaches its own engine); the rule is removed by the uninstaller. Both are written to the setup log (`SECURITY:` / `FIREWALL:` lines) and asserted by `tools/verify_install.ps1` in CI.
* **Uninstall**: removes program files, Start Menu group, Desktop shortcut, the Apps & features entry, the copied-model folder, `install.json`, and the per-user settings/log/WebView2-profile folders (`%APPDATA%` and `%LOCALAPPDATA%\com.nouman.medgemma.offline`, of every Windows profile on the PC), the firewall rule, and stops a still-running app first. **Your model folder is never touched.**
* Every launch: a missing/moved/renamed/unusable model folder shows **"Backend model files not found"** (+ reason) and a folder browser; the new path is validated, saved, and the model reloaded.
* **Signing**: CI signs `medgemma-offline.exe`, `mg-probe.exe`, the installer and the uninstaller (Authenticode, SHA-256, timestamped). A **self-signed** certificate is supported and is enough to prove the files were not altered after the build; Windows cannot tell who made it, so SmartScreen may still warn on first run ("More info" -> "Run anyway"). Do not install the certificate as a trusted root. One-time setup:
  1. On Windows run `powershell -ExecutionPolicy Bypass -File tools\new_selfsigned_cert.ps1` (creates the certificate, writes the two secret values, never touches the repository).
  2. Add repository secrets `WINDOWS_CERTIFICATE` (content of `WINDOWS_CERTIFICATE.txt`) and `WINDOWS_CERTIFICATE_PASSWORD`, then delete or privately store the output folder.
  3. Push. Pull requests from forks have no secrets and build an unsigned installer (with a warning); every other run requires the secrets and fails with a precise message if they are missing or wrong.
  Use the same certificate for every release, so the signer stays the same. Certificate and key files (`*.pfx`, `*.p12`, `*.pem`, `*.key`, `cert/`, ...) are listed in `.gitignore` so they cannot be committed by accident.

## 5. Supervisor test plan (clean offline Windows PC)

1. Take `Clinora-Setup-*-with-WebView2.exe` (from the workflow's artifact) and the `models` folder (section 1) on an SSD/USB. Disconnect the network.
2. Run the installer: destination defaults under `C:\`; GPU on a PC without GPU -> red text + Next disabled; CPU -> Next enabled; model page lists the four choices with their memory check. Tick the Desktop shortcut. Finish.
3. *Settings -> Apps -> Installed apps*: "Clinora" with version and publisher is listed. Start Menu has the "Clinora" group.
4. Launch it. Open the **Model** menu: choices that need more memory than the PC has are disabled with a red reason; pick another model / 8-bit / 16-bit, switch CPU / GPU. **Help -> About Clinora**, **Help -> Check for Updates**.
5. Attach a JPG, a scanned PDF, a text PDF, a CSV (**+ -> Attach file**), take a photo (**+ -> Camera**), send. Expect a **normal direct answer** for text and documents (PDF / CSV / TXT / DOCX), and the structured `Findings / Impression / Recommendations` report only when a radiology image is attached; live and measured tok/s.
6. **Download report (PDF)** -> form -> native Save dialog -> open the PDF (header, the original question, Findings / Impression / Recommendations - or "Response" for a normal answer -, every attached image, model, timestamp, disclaimer; **File -> Save Report as PDF** does the same).
7. Rename the models folder, relaunch -> "Backend model files not found" + folder picker -> pick it -> chat works.
8. Header memory mode "Free RAM after every answer": `llama-server.exe` disappears after the answer, returns on the next message.
9. Uninstall from *Settings -> Apps -> Clinora -> Uninstall* (or the Start Menu "Uninstall"). Check: the install folder (`C:\Program Files\Clinora`) gone, Start Menu group gone, Desktop shortcut gone, entry gone from Apps, `%APPDATA%\com.nouman.medgemma.offline` and `%LOCALAPPDATA%\com.nouman.medgemma.offline` gone, the models folder still intact.
10. Problems with model files: `<install folder>\tools\mg-probe.exe doctor --dir <models>`.
*Large models are slow on small machines: the 27B is dense (every weight is read for every token). If answers are slow, choose 4B or 8-bit in the Model menu.*

## 6. The clinical UI

**Menus (Windows and Linux, same window):** *File* - New Case, Save Report as PDF (the latest answer), Exit. *Model* - Select Model (4B / 27B: use it if loaded, load it otherwise), Select Quantization (8-bit / 16-bit: disabled with "Unload it first" when the model is loaded in the other precision), Switch CPU / GPU, Unload (per loaded model, or all), Change Model Folder, and the minimum-memory table with this PC's memory. The **Model Selection** control in the chat window appears only when both models are in the folder. *Help* - Check for Updates, About Clinora.

**Output rules (decided per message):**
1. text only -> normal direct answer (never a report);
2. only documents (PDF, DOCX, CSV, TXT) without radiology images -> normal direct answer;
3. text + documents without radiology images -> normal answer based on the data;
4. **radiology image(s) attached -> the full structured report (Findings, Impression, Recommendations)**;
5. the downloadable PDF always contains the original question and **every** attached image (each page of a scanned PDF too); a normal answer is printed as "Response", a radiology answer as the three report sections. The chat itself follows rules 1-4: in a normal answer the page never shows report cards, even if a model writes headings.

How "radiology image" is decided: an image file / camera photo that is nearly **grayscale, not a white page and mostly dark** (X-ray, CT, MRI, mammogram, ultrasound) is flagged *Radiology ✓* on its chip. Colour photos, screenshots and photographed documents are *Not radiology*; PDF pages (even scanned ones) are always documents. This is a heuristic (`src/radiology.ts`, unit-tested) - **click the chip's tag to correct it** and the next answer follows your choice.

**Files:** PDF from any producer (LaTeX, Word, CamScanner, scanners, browsers, printers - text pages become text, scanned pages become images, damaged cross-reference tables are rebuilt, junk before `%PDF` and wrong extensions are recognised, password-protected files give a clear message), DOCX, CSV/TSV, TXT/MD/JSON, and images in **JPG, JPEG, PNG, BMP, GIF, WEBP, TIFF/TIF, SVG, HEIC, HEIF, AVIF, ICO** (+ JPE, JFIF, APNG, DIB, HIF ...). The format is read from the first bytes, not the extension. HEIC/HEIF (libheif), TIFF (UTIF) and an AVIF fallback (libaom) are bundled and run offline in the page; SVG is drawn as an image (its scripts and external links never run).

Offline/private indicator, light/dark theme, welcome screen with clinical starters, "+" menu (attach files / camera), attachment chips with thumbnails, **streaming answers**, **live tokens/second while streaming and measured tokens/second after each answer**, memory-mode selector, "Download report (PDF)", Copy.
The UI is exercised in a **real browser engine** against a mocked backend (`tools/ui_check.py` in Firefox in CI; I ran the same checks in Chromium locally: menus, memory/CPU/GPU warnings, the output rules, 14 image formats, text / scanned / damaged PDFs, update notice, report PDF). It has *not* been run inside the real WebView2 / WebKitGTK window by me; CI does the Windows part (section 7).

## 6b. Linux packages, signing and updates

* **AppImage** (universal), **.deb** (Ubuntu, Debian, Linux Mint, Pop!_OS, Zorin, ...), **.rpm** (Fedora, RHEL, CentOS, AlmaLinux, Rocky Linux, openSUSE). Built by the `linux-packages` job on Ubuntu 22.04 (older glibc). The llama.cpp CPU and Vulkan engines are inside the package (`/usr/lib/Clinora/backend/cpu|vulkan`, or the mounted image for the AppImage); the model files stay yours: run the app, then **Model -> Change Model Folder** (or the first-start dialog). Runtime needs WebKitGTK 4.1 + GTK 3 (the deb/rpm declare them); the GPU engine needs the Vulkan loader and a driver, otherwise the red "GPU is not available in Current System" is shown.
* **Signing (self-made GPG key, repository secrets - the Linux counterpart of the Windows certificate):**
  1. On a trusted Linux/macOS PC run `tools/new_linux_gpg_key.sh` (creates the key, prints its fingerprint, writes the two secret values, never touches the repository).
  2. Add repository secrets `LINUX_GPG_PRIVATE_KEY` (content of `LINUX_GPG_PRIVATE_KEY.txt`) and `LINUX_GPG_PASSPHRASE`; delete or privately store the output folder; publish the fingerprint where users can compare it.
  3. Push. Pull requests from forks have no secrets and get unsigned packages (with a warning); every other run requires the secrets and fails with a precise message if they are missing or wrong.

  `tools/sign_linux.sh` embeds the signature in the **.rpm**, writes a detached `.asc` for **every** file, `SHA256SUMS` + `SHA256SUMS.asc`, the public key (`clinora-linux-signing-public.asc`) and `FINGERPRINT.txt`, then verifies all of it with a fresh keyring (`gpg --verify`, `rpm -K`). The .deb and AppImage formats have no portable embedded signature, so theirs is the detached `.asc`. Verify a download: `gpg --import clinora-linux-signing-public.asc && gpg --verify Clinora_*.deb.asc Clinora_*.deb` (compare the fingerprint!); for rpm: `sudo rpm --import clinora-linux-signing-public.asc && rpm -K Clinora-*.rpm`. A self-made key proves the files were not changed after the build and come from the key's holder; it is not a certificate from a trusted authority.
* **Camera on Linux:** WebKitGTK denies camera access unless the app answers the permission request, so the shell allows the **camera only** (everything else - microphone, location, notifications - stays denied). Windows keeps WebView2's own behaviour. An AppImage needs `libfuse2` on the host (or run it with `--appimage-extract-and-run`); the .deb / .rpm do not.
* **Updates:** the app tells you inside the window when a newer **GitHub release** exists (once per start, 8 s after launch, plus **Help -> Check for Updates**): a notice bar with the version, release notes, the file that fits this computer (Setup .exe / AppImage / .deb / .rpm) and a button that opens the release page in your browser. It never downloads or installs anything by itself. This is the **only** network request the app can make (one HTTPS GET to `api.github.com/repos/<owner>/<repo>/releases/latest`; no data about you or any patient is sent; it honours `HTTPS_PROXY` and the system certificate store). Set `"check_updates": false` in `config.json` to switch the automatic check off. The repository is `NoumanAsghar3000/Clinora-Desktop` (`REPO` in `src-tauri/src/update.rs`) - change it if you fork. `tools/offline_audit.py` enforces that `update.rs` is the only network code and may only name GitHub hosts. Pre-releases and drafts are never announced.

## 7. What the GitHub Actions workflow runs (any failing step fails the run)

Concurrency control (a newer push cancels an older run; tags never), per-job timeouts, download retries, pinned llama.cpp tag.
* `verify-linux`: Rust tests (requirements table, explicit selection, **MedGemma-only restriction**, fine-tune detection, **GGUF validator incl. all naming variants / fine-tune names / mismatched pairs / split files**, CPU/GPU messages, session key file, supervisor vs the **real llama-server b12244** + a tiny Gemma-3-arch model), TypeScript tests (output rules, radiology heuristic, image decoders, PDF with question + images), UI build, **offline audit**, artifact-checker self-test, **Linux signing self-test**, update-check unit tests, and **the real load / unload commands against fake engines on Tauri's mock runtime** (two models at once, unload-first rule, summed memory, restart restore, other-AI-model rejection, fine-tunes, idle unload + wake).
* **Real backend in Chrome** (last step of `verify-linux`, `tools/run_real_backend_ui_test.sh`): the BUILT UI in the runner's Google Chrome talks over a tiny HTTP bridge (`real_backend_bridge` in `src-tauri/src/main.rs`, `tools/ui_mock/real-bridge.js`) to the REAL Rust commands: **two real llama-server processes at once** (a 27B-style and a 4B-style tiny MedGemma model, 8-bit Q8_0 and 16-bit F16, each with a real tiny vision projector from `tools/make_tiny_gemma3.py` + `tools/make_tiny_mmproj.py`), real image chats through each, the **real free-RAM reading** (refused with the exact text when the runner really has less free RAM, allowed when it has enough; the thresholds are also driven with `MG_TEST_FREE_GB`), the unload-first rule, unload / restart restore / idle unload + wake, the MedGemma-only scan with the exact warning, and the real report saving. A second pass runs `tools/e2e_model_steps.mjs` - the same steps the Windows end-to-end runs - against a single-model folder, so the Windows script is exercised on Linux before it ever runs on Windows. Test-only environment knobs (never set for users): `MG_TEST_MEMORY_GB` (pretend installed RAM), `MG_TEST_FREE_GB` (pretend free RAM), `MG_TEST_KEEP_REAL_FREE_RAM` (keep the real reading when the installed RAM is pretended), `MG_TEST_ENGINE_ROOT` (test builds only).
* `linux-packages`: AppImage + .deb + .rpm, GPG signing, then the .deb is **installed**, started with the tiny model (engine found, `--api-key-file`, memory + GPU warnings) and removed; the AppImage is started the same way; the .rpm is installed on **Fedora** with real `dnf`/`rpm`, its signature verified, and removed.
* `ui-browser`: the built UI driven in **headless Firefox** against the mocked backend (`ui_check.py`: menus, warnings, output rules, image formats, PDFs, updates); screenshots uploaded as `ui-screenshots`.
* `build` (real Windows runner; **slim and with-WebView2**): Rust tests on Windows, `tauri build` (Rust/Tauri + frontend), `mg-probe`, pinned engine download + trim, smoke tests (hardware probe + model listing; staged `llama-server.exe` serving a Gemma-3-arch model), **Inno Setup build**, SHA-256 sums, installers uploaded first, then:
  * **slim lifecycle**: silent install -> `verify_install.ps1` (registration, shortcuts, files) -> uninstall -> zero-leftover verification (or the correct refusal when the runner lacks WebView2);
  * **bundled lifecycle**: install the **older 0.0.1** build, plant a stale file, **upgrade**, assert upgrade detection / one uninstall entry / new version / stale file gone / Desktop shortcut;
  * **E2E in the real WebView2** (`tools/e2e_webview.mjs`): installed app with a **missing model folder** -> "Backend model files not found" -> re-link -> persisted -> attach CSV/TXT/**PDF**/PNG -> **fake-camera capture** -> **one request with text + CSV + TXT + PDF + PNG + camera photo** (the CI test model has no projector, so the real server's "image input is not supported" proves the image parts arrived) -> text-only request answered (streamed, measured tok/s) -> report form -> **PDF saved and text-extracted** (title, patient, sections, file names, timestamp, disclaimer) -> no resource fetched from outside the app;
  * **uninstall + zero-leftover verification** (files, Start Menu, Desktop, registry, per-user data, processes);
  * evidence artifact `test-evidence` (e2e JSON, saved PDF, setup logs, and - best effort, non-blocking because it needs an interactive desktop - wizard screenshots + asserted wizard-state log from the REAL wizard with the REAL probe).
* `verify-artifacts`: downloads this run's installers and runs `tools/check_artifacts.py` (real Windows executables, Inno Setup signature, sizes, SHA-256 sums, bundled larger than slim).
The e2e uses env-gated test hooks (`MG_TEST_PICK_FOLDER`, `MG_TEST_SAVE_PATH` replace ONLY the two native dialogs a headless test cannot click; `MG_TEST_MEMORY_GB` pretends a bigger installed memory, because the tiny test model counts as 4B 16-bit = 24 GB); never set for users.
**After a run**, a supervisor can confirm everything without a browser: `python tools/verify_actions_run.py --repo OWNER/REPO` (needs the GitHub CLI). browser-use is **not** used (see `docs/OPTIONAL_browser_use_verification.md` for why and an optional prompt).

## 8. Verification status (honest)

A fresh copy containing only the git-tracked files was run through the Linux CI commands (npm ci/test/build, offline audit, checker self-test, Firefox UI check, `cargo test -p mg-core`): all green, `Cargo.lock` unchanged. That simulation also caught two repo-level traps now fixed: `.gitignore` was excluding the test fixtures, and one test-server race was flaky under CPU load.

| Item | Status |
|---|---|
| Requirement table, explicit selection, CPU/GPU messages, GGUF validator (real gguf-py fixtures with real 27B/4B geometry), **every naming style** (Unsloth, kelkalot, mradermacher-style, bartowski, unofficial-jona names from your brief, custom fine-tune names, 16-bit), flat folders paired by projector width, split files, text-only detection | **Verified**: 42 Rust tests (38 unit + 3 integration + 1 against the real llama-server); the 38 unit tests also **executed as a Windows executable under Wine** |
| Supervisor vs the **real llama-server b12244** (Linux), incl. its answer to an image sent to a model without projector | **Verified** |
| **Real Windows `llama-server.exe`** with the trimmed file set | **Verified under Wine** (and runs on a Windows runner in CI) |
| **Installer lifecycle** with the real Inno Setup: install 0.0.1 -> upgrade 1.0.0 (detected, stale file removed, one entry) -> Apps & features key, Start Menu group, optional Desktop shortcut -> uninstall = no folder, no shortcuts, no registry entry, no per-user data | **Verified under Wine** (silent mode, 32-bit hardware-helper stand-in) |
| Installer wizard pages (red GPU text + Next disabled, CPU re-enables, <4 GB block, GPU present, model page) | **Verified under Wine** with screenshots and the wizard's own state log |
| **UI in a real browser engine** (mocked backend): re-link dialog with reason, menus, attachments, camera (fake device), streaming + live tok/s, clinical cards, report -> PDF built and handed to the save command, forced-slow dialog + banner, theme, New case | **Verified**: 23 checks, screenshots |
| Whole Rust workspace incl. the Tauri shell | **Compiles for the Windows target** |
| Report generation + PDF text extraction; offline audit (negative-tested); artifact checker (self-tested); all 13 PowerShell sources, workflow YAML, Node/Python tools | **Verified** (parsed / run) |
| Real-WebView2 UI, camera in WebView2, native Save dialog, silent install/upgrade/uninstall on a real Windows runner, real probe in the wizard, Apps & features in Windows Settings | **Written and wired into CI, not executed by me** - the first Actions run is the proof (`test-evidence`, `ui-screenshots`) |
| **Loading your real fine-tuned or Hugging Face 27B / 4B weights, real mammography analysis, real speed** | **Requires your files.** Names/contents/pairing are validated and explained, `doctor` reports; the real vision path is unproven until you run it |
