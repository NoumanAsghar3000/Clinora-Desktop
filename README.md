# Clinora Desktop – Offline MedGemma Medical AI for Windows & Linux

Clinora Desktop is a fully offline, multimodal medical AI desktop application powered by Google's MedGemma 4B and 27B models.

It allows users to analyze medical images, X-rays, PDFs, and documents locally on their computers without cloud-based AI inference or sending patient data to external AI services.

![Clinora Clinical Assistant main window](screenshots/6-main-window.png)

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
| **Linux** | `Clinora_1.1.0_amd64.deb` | For Ubuntu / Debian / Linux Mint / Pop!_OS | [Download](https://github.com/NoumanAsghar3000/Clinora-Desktop/releases/download/v1.0.0/Clinora_1.1.0_amd64.deb) |
| **Linux** | `Clinora-1.1.0-1.x86_64.rpm` | For Fedora / RHEL / CentOS / AlmaLinux / Rocky | [Download](https://github.com/NoumanAsghar3000/Clinora-Desktop/releases/download/v1.0.0/Clinora-1.1.0-1.x86_64.rpm) |

> **Tip:** Prefer the **with-WebView2** Windows installer on clean Windows 10 / LTSC machines.  
> **Note:** All packages above belong to the **v1.0.0** release. Linux `.deb` / `.rpm` filenames include `1.1.0` from the internal package revision used at build time; the published release tag is **v1.0.0**.

## Technology

Tauri 2, Rust, TypeScript, llama.cpp, and MedGemma.

## Important Medical Disclaimer

Clinora is an AI research and support tool. Its outputs may be inaccurate and must not replace professional medical judgment or clinical validation.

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

### Installer Wizard

**1. Destination** — Choose the installation directory.

![Clinora installer destination](screenshots/1-destination.png)

**2. Processor – CPU** — Select CPU as the compute device.

![Clinora CPU selection](screenshots/2-processor-cpu.png)

**2b. No CPU Available** — Red warning when CPU is not available. Next button stays disabled.

![Clinora no CPU warning](screenshots/2b-no-cpu.png)

**3. Processor – GPU** — Select GPU when available for faster inference.

![Clinora GPU selection](screenshots/3-processor-gpu.png)

**4. Model Page** — Select the folder containing MedGemma model files during installation.

![Clinora model folder selection](screenshots/4-model-page.png)

### Runtime Warnings & Safety

**5. Red Memory Warning** — Clear red warning when free RAM is insufficient.

![Clinora low memory warning](screenshots/5-red-warning.png)

**5b. Forced Banner** — Persistent safety banner when hardware limits are exceeded.

![Clinora forced safety banner](screenshots/5b-forced-banner.png)

**5c. Re-link Dialog** — When the model folder is moved or deleted, reconnect it from this dialog.

![Clinora model re-link dialog](screenshots/5c-relink-dialog.png)

**5d. MedGemma Only** — App strictly accepts only MedGemma models and rejects others.

![Clinora MedGemma-only restriction](screenshots/5d-only-medgemma.png)

### Main Application

**6. Main Window** — Shown after successful model connection.

![Clinora Clinical Assistant main window](screenshots/6-main-window.png)

**6b. Theme Settings** — Light and dark theme support.

![Clinora theme settings](screenshots/6b-theme.png)

**6c. Model Menu** — Choose model size (4B / 27B), quantization (8-bit / 16-bit), and CPU or GPU.

![Clinora model menu](screenshots/6c-model-menu.png)

**6d. Model Selection** — Appears only when both 4B and 27B models are available.

![Clinora model selection](screenshots/6d-model-selection.png)

**6e. Memory Menu** — Live memory status and requirements for the selected model.

![Clinora memory menu](screenshots/6e-memory-menu.png)

### Chat, Camera & Attachments

**7a. Camera Capture** — Capture photos from the device camera and send them for analysis.

![Clinora camera capture](screenshots/7a-camera.png)

**7b. Attachments** — Attach PDF, DOCX, CSV, TXT, and common image formats using the “+” button.

![Clinora file attachments](screenshots/7b-attachments.png)

### Answers & Reports

**8. Plain Text Answer** — Direct answer when only text or non-radiology documents are provided.

![Clinora plain text answer](screenshots/8-plain-answer.png)

**8b. Structured Report Cards** — Full medical report (Findings, Impression, Recommendations) when radiology images are present.

![Clinora structured medical report](screenshots/8b-answer-cards.png)

**9. Report Export Dialog** — Download the complete report as a professional PDF.

![Clinora PDF report export](screenshots/9-report-dialog.png)

### About & Updates

**10. About Screen** — Application information, version, and license details.

![Clinora about screen](screenshots/10-about.png)

**10b. Update Notice** — Automatic check for new versions via GitHub Releases.

![Clinora update notice](screenshots/10b-update-notice.png)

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
1. Download the installer from the table above (prefer **with-WebView2**).
2. Run the installer.
3. Choose install location (default: `C:\Program Files\Clinora`).
4. Select CPU or GPU.
5. Select the folder that contains your model files.
6. Finish and launch Clinora.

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
