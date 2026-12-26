# Clinora Desktop – Offline MedGemma Medical AI for Windows & Linux

Clinora Desktop is a fully offline, multimodal medical AI desktop application powered by Google's MedGemma 4B and 27B models.

It allows users to analyze medical images, X-rays, PDFs, and documents locally on their computers without cloud-based AI inference or sending patient data to external AI services.

![Clinora Clinical Assistant main window](screenshots/05-main-window.png)

## Key Features

- Fully offline medical AI inference
- MedGemma 4B and 27B multimodal models (Gemma 3 architecture)
- Medical image and X-ray analysis
- PDF and document analysis
- Local AI chat with file attachments and camera capture
- Structured medical report generation (Findings, Impression, Recommendations)
- PDF report export with images
- CPU and GPU inference support
- Dual model loading with free-RAM safety checks
- Support for self-trained / fine-tuned MedGemma models
- Professional signed installers for Windows and Linux

## Download Clinora Desktop

Download the latest version from the [Releases](https://github.com/NoumanAsghar3000/Clinora-Desktop/releases) page.

| Platform | File | Description | Download |
|----------|------|-------------|---------|
| **Windows** | `Clinora-v1.0.0-Windows-x64.exe` | Slim installer (requires WebView2 already installed) | [Download](https://github.com/NoumanAsghar3000/Clinora-Desktop/releases/download/v1.0.0/Clinora-v1.0.0-Windows-x64.exe) |
| **Windows** | `Clinora-v1.0.0-Windows-x64-with-WebView2.exe` | **Recommended** – includes WebView2 runtime | [Download](https://github.com/NoumanAsghar3000/Clinora-Desktop/releases/download/v1.0.0/Clinora-v1.0.0-Windows-x64-with-WebView2.exe) |
| **Linux** | `Clinora_1.0.0_amd64.AppImage` | Universal AppImage (most distributions) | [Download](https://github.com/NoumanAsghar3000/Clinora-Desktop/releases/download/v1.0.0/Clinora_1.0.0_amd64.AppImage) |
| **Linux** | `Clinora_1.0.0_amd64.deb` | For Ubuntu / Debian / Linux Mint / Pop!_OS | [Download](https://github.com/NoumanAsghar3000/Clinora-Desktop/releases/download/v1.0.0/Clinora_1.1.0_amd64.deb) |
| **Linux** | `Clinora-1.0.0_x64.rpm` | For Fedora / RHEL / CentOS / AlmaLinux / Rocky | [Download](https://github.com/NoumanAsghar3000/Clinora-Desktop/releases/download/v1.0.0/Clinora-1.1.0-1.x86_64.rpm) |

> **Tip:** Prefer the **with-WebView2** Windows installer on clean Windows 10 / LTSC machines.  
> **Note:** All packages above belong to the **v1.0.0** release. Linux `.deb` / `.rpm` filenames include `1.1.0` from the internal package revision used at build time; the published release tag is **v1.0.0**.

## Technology

Tauri 2, Rust, TypeScript, llama.cpp, and MedGemma.

## Important Medical Disclaimer

Clinora is an AI research and support tool. Its outputs may be inaccurate and must not replace professional medical judgment or clinical validation.

---

## Windows Prerequisite – Microsoft Visual C++ Redistributable (x64)

**Clinora requires the Microsoft Visual C++ Redistributable (x64)** on Windows.

If your system does not have it installed, the installer or `mg-probe.exe` may show this error:

> **mg-probe.exe – System Error**  
> The code execution cannot proceed because **VCRUNTIME140.dll** was not found. Reinstalling the program may fix this problem.

![VCRUNTIME140.dll missing – install Visual C++ Redistributable](screenshots/03d-vcredist-missing.png)

### How to fix

1. Download the official package (one-click):  
   **[Download Microsoft Visual C++ Redistributable (x64)](https://aka.ms/vs/17/release/vc_redist.x64.exe)**
2. Run `vc_redist.x64.exe` and complete the installation.
3. Restart the Clinora installer (or open the app again).

Install this **before** running Clinora if you are on a clean Windows 10 / 11 / LTSC machine.

---

## Download Model Files (Required)

You must download **both** the model brain (`.gguf`) **and** the matching vision projector (`mmproj`) file.  
Keep both files in the **same folder**.

### Recommended Source: kelkalot (MedGemma 4B)

#### 8-bit (Recommended for most users)

| File | Size | Direct Download |
|------|------|-----------------|
| **Model Brain** (`medgemma-4b-it-Q8_0.gguf`) | ~4.13 GB | [Download 8-bit Model](https://huggingface.co/kelkalot/medgemma-4b-it-GGUF/resolve/main/medgemma-4b-it-Q8_0.gguf) |
| **Vision Projector** (`mmproj-medgemma-4b-it-Q8_0.gguf`) | ~591 MB | [Download 8-bit mmproj](https://huggingface.co/kelkalot/medgemma-4b-it-GGUF/resolve/main/mmproj-medgemma-4b-it-Q8_0.gguf) |

**Instructions for 8-bit:**
1. Download **both** files above.
2. Put them together in one folder (example: `D:\models\4b\` or `~/models/4b/`).
3. Both files are **required**. The app will not analyze images without the `mmproj` file.

#### 16-bit (Higher quality, needs more RAM)

| File | Size | Direct Download |
|------|------|-----------------|
| **Model Brain** (`medgemma-4b-it-F16.gguf`) | ~7.77 GB | [Download 16-bit Model](https://huggingface.co/kelkalot/medgemma-4b-it-GGUF/resolve/main/medgemma-4b-it-F16.gguf) |
| **Vision Projector** (`mmproj-medgemma-4b-it-F16.gguf`) | ~851 MB | [Download 16-bit mmproj](https://huggingface.co/kelkalot/medgemma-4b-it-GGUF/resolve/main/mmproj-medgemma-4b-it-F16.gguf) |

**Instructions for 16-bit:**
1. Download **both** files above.
2. Put them together in one folder.
3. Both files are **required**.

> **Note about 429 Rate Limit Error**  
> If you see a **429 – Rate limit** page on Hugging Face, it is temporary.  
> Solutions: log in to Hugging Face, wait a few minutes, or use:
> ```bash
> huggingface-cli download kelkalot/medgemma-4b-it-GGUF --include "medgemma-4b-it-Q8_0.gguf" "mmproj-medgemma-4b-it-Q8_0.gguf" --local-dir ./4b
> ```

### Alternative Repositories

| Source | Link |
|--------|------|
| Unsloth 4B | [unsloth/medgemma-4b-it-GGUF](https://huggingface.co/unsloth/medgemma-4b-it-GGUF) |
| mradermacher 4B | [mradermacher/medgemma-4b-it-GGUF](https://huggingface.co/mradermacher/medgemma-4b-it-GGUF) |
| Unsloth 27B | [unsloth/medgemma-27b-it-GGUF](https://huggingface.co/unsloth/medgemma-27b-it-GGUF) |

### Self-Trained / Fine-Tuned Models Also Supported

**Clinora fully supports self-trained and fine-tuned MedGemma models** (both **4B** and **27B** multimodal) based on the **Gemma 3 architecture**.

- Train or fine-tune MedGemma 4B / 27B on your own dataset (mammography, X-ray, CT, pathology) on Google Colab, Kaggle, or any GPU cloud.
- Convert the trained model to **GGUF** format (8-bit or 16-bit).
- Place the `.gguf` model brain **and** the matching `mmproj` vision file in the same folder.
- Clinora detects the model from the **GGUF header**, not from fixed file sizes or names.
- File size may differ from public models — this is expected and fully supported.
- **Only MedGemma 4B / 27B multimodal models** are accepted. Any other model family is rejected with a clear red warning.

---

## App Screenshots

### Main Window

![Clinora Clinical Assistant main window](screenshots/05-main-window.png)

### Model & Settings

**Model menu** — Choose model size (4B / 27B), quantization (8-bit / 16-bit), and CPU or GPU.

![Clinora model menu](screenshots/02-model-menu.png)

**Model selection** — Appears when both 4B and 27B models are available.

![Clinora model selection](screenshots/02a-model-selection.png)

**Memory menu** — Live memory status and requirements.

![Clinora memory menu](screenshots/03-memory-menu.png)

**Theme settings** — Light and dark theme support.

![Clinora theme settings](screenshots/08-theme.png)

### Safety & Warnings

**Re-link dialog** — When the model folder is moved or deleted, reconnect it here.

![Clinora re-link dialog](screenshots/01-relink-dialog.png)

**Low memory warning** — Red warning when free RAM is insufficient.

![Clinora low memory warning](screenshots/03b-red-warning.png)

**CPU / hardware notice** — Warning when the selected device is not available.

![Clinora no CPU warning](screenshots/03c-no-cpu.png)

**MedGemma only** — App accepts only MedGemma models and rejects others.

![Clinora MedGemma-only mode](screenshots/02d-only-medgemma.png)

**VCRUNTIME140.dll missing** — Install Microsoft Visual C++ Redistributable (x64) if this dialog appears.

![VCRUNTIME140.dll missing](screenshots/03d-vcredist-missing.png)

### Chat, Camera & Reports

**Plain text answer** — Direct answer when only text or non-radiology documents are provided.

![Clinora plain text answer](screenshots/04-plain-answer.png)

**Radiology chip** — Images are tagged as radiology or non-radiology.

![Clinora radiology chip](screenshots/04b-radiology-chip.png)

**Structured report cards** — Findings, Impression, Recommendations when radiology images are present.

![Clinora structured report](screenshots/04c-report-cards.png)

**Report export** — Download the complete report as a professional PDF.

![Clinora report export](screenshots/05a-report-dialog.png)

**Camera capture** — Capture photos and send them for analysis.

![Clinora camera](screenshots/06-camera.png)

### About & Updates

**About screen** — Application information, version, and license.

![Clinora about](screenshots/02b-about.png)

**Update notice** — Automatic check for new versions via GitHub Releases.

![Clinora update notice](screenshots/07-update-notice.png)

---

## Recommended Folder Structure

```
models/
  4b/
    medgemma-4b-it-Q8_0.gguf
    mmproj-medgemma-4b-it-Q8_0.gguf
    (optional) medgemma-4b-it-F16.gguf
    (optional) mmproj-medgemma-4b-it-F16.gguf
  27b/
    medgemma-27b-it-Q8_0.gguf
    mmproj-F16.gguf
```

---

## Installation Steps

### Windows
1. **Install Microsoft Visual C++ Redistributable (x64)** if not already installed:  
   [Download vc_redist.x64.exe](https://aka.ms/vs/17/release/vc_redist.x64.exe)
2. Download the Clinora installer (prefer **with-WebView2**).
3. Run the installer.
4. Choose install location (default: `C:\Program Files\Clinora`).
5. Select CPU or GPU.
6. Select the folder that contains your model files.
7. Finish and launch Clinora.

If you see **VCRUNTIME140.dll was not found**, install the redistributable from the link above, then run the installer again.

### Linux
1. Download AppImage / `.deb` / `.rpm` from the table above.
2. Install the package (or make AppImage executable: `chmod +x Clinora_*.AppImage`).
3. Launch the app → **Model → Change Model Folder** and select your models folder.

---

## First Launch

1. Open Clinora.
2. If the model folder is missing or moved, the app shows:  
   **“Backend model files not found”** → click **Browse** and select the correct folder.
3. Go to **Model** menu and choose:
   - Model (4B / 27B)
   - Quantization (8-bit / 16-bit)
   - CPU or GPU
4. Start chatting. Use the **+** button to attach files or take a photo.

---

## System Requirements (Installed RAM)

Aligned with the **v1.0.0** release notes:

| Model              | 8-bit     | 16-bit    |
|--------------------|-----------|-----------|
| MedGemma 4B        | 12 GB     | 16 GB     |
| MedGemma 27B       | 64 GB     | 96 GB     |

### Dual Model Free RAM Requirements

Shown only when one model is already loaded and the user tries to load the second:

| Already Loaded | Trying to Load       | Free RAM Required |
|----------------|----------------------|-------------------|
| 27B            | 4B (8-bit)           | 12 GB            |
| 27B            | 4B (16-bit)          | 16 GB            |
| 4B             | 27B (8-bit)          | 48 GB            |
| 4B             | 27B (16-bit)         | 64 GB            |

---

## License

Licensed under the **Apache License 2.0**.
