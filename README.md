# Clinora

**Fully offline medical AI desktop application** powered by MedGemma 4B & 27B multimodal models.

Clinora runs completely offline after installation. You download the model files yourself and point the app at the folder. The app never downloads anything.

- **Windows**: Professional signed installers (slim + WebView2-bundled)
- **Linux**: AppImage, .deb, and .rpm packages
- Built with Tauri 2 (Rust) + TypeScript + llama.cpp

---

## 1. Download App (Windows & Linux)

| Platform | File | Description | Download |
|----------|------|-------------|---------|
| **Windows** | `Clinora-v1.0.0-Windows-x64.exe` | Slim installer (requires WebView2 already installed) | [Download](https://github.com/NoumanAsghar3000/Clinora-Desktop/releases/download/v1.0.0/Clinora-v1.0.0-Windows-x64.exe) |
| **Windows** | `Clinora-v1.0.0-Windows-x64-with-WebView2.exe` | **Recommended** – includes WebView2 runtime | [Download](https://github.com/NoumanAsghar3000/Clinora-Desktop/releases/download/v1.0.0/Clinora-v1.0.0-Windows-x64-with-WebView2.exe) |
| **Linux** | `Clinora_1.0.0_amd64.AppImage` | Universal AppImage (most distributions) | [Download](https://github.com/NoumanAsghar3000/Clinora-Desktop/releases/download/v1.0.0/Clinora_1.0.0_amd64.AppImage) |
| **Linux** | `Clinora_1.1.0_amd64.deb` | For Ubuntu / Debian / Linux Mint / Pop!_OS | [Download](https://github.com/NoumanAsghar3000/Clinora-Desktop/releases/download/v1.0.0/Clinora_1.1.0_amd64.deb) |
| **Linux** | `Clinora-1.1.0-1.x86_64.rpm` | For Fedora / RHEL / CentOS / AlmaLinux / Rocky | [Download](https://github.com/NoumanAsghar3000/Clinora-Desktop/releases/download/v1.0.0/Clinora-1.1.0-1.x86_64.rpm) |

> **Tip:** Prefer the **with-WebView2** Windows installer on clean Windows 10 / LTSC machines.

### Download via Terminal (One-Click)

**Windows (PowerShell)**

```powershell
# Recommended – with WebView2 runtime
Invoke-WebRequest -Uri "https://github.com/NoumanAsghar3000/Clinora-Desktop/releases/download/v1.0.0/Clinora-v1.0.0-Windows-x64-with-WebView2.exe" -OutFile "Clinora-with-WebView2.exe"

# Slim installer (WebView2 must already be installed)
Invoke-WebRequest -Uri "https://github.com/NoumanAsghar3000/Clinora-Desktop/releases/download/v1.0.0/Clinora-v1.0.0-Windows-x64.exe" -OutFile "Clinora-slim.exe"
```

**Linux (Terminal)**

```bash
# AppImage (universal)
wget https://github.com/NoumanAsghar3000/Clinora-Desktop/releases/download/v1.0.0/Clinora_1.0.0_amd64.AppImage
chmod +x Clinora_1.0.0_amd64.AppImage

# .deb (Ubuntu / Debian / Mint)
wget https://github.com/NoumanAsghar3000/Clinora-Desktop/releases/download/v1.0.0/Clinora_1.1.0_amd64.deb
sudo dpkg -i Clinora_1.1.0_amd64.deb

# .rpm (Fedora / RHEL / CentOS)
wget https://github.com/NoumanAsghar3000/Clinora-Desktop/releases/download/v1.0.0/Clinora-1.1.0-1.x86_64.rpm
sudo rpm -i Clinora-1.1.0-1.x86_64.rpm
```

---

## 2. Download Model Files (Required)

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
> Solutions:
> - Log in to your Hugging Face account first
> - Wait a few minutes and try again
> - Or use the command line (more reliable):
>   ```bash
>   huggingface-cli download kelkalot/medgemma-4b-it-GGUF --include "medgemma-4b-it-Q8_0.gguf" "mmproj-medgemma-4b-it-Q8_0.gguf" --local-dir ./4b
>   ```

### Alternative Repositories

| Source | Link |
|--------|------|
| Unsloth 4B | [unsloth/medgemma-4b-it-GGUF](https://huggingface.co/unsloth/medgemma-4b-it-GGUF) |
| mradermacher 4B | [mradermacher/medgemma-4b-it-GGUF](https://huggingface.co/mradermacher/medgemma-4b-it-GGUF) |
| Unsloth 27B | [unsloth/medgemma-27b-it-GGUF](https://huggingface.co/unsloth/medgemma-27b-it-GGUF) |

---

### **Self-Trained / Fine-Tuned Models Also Supported**

**Clinora fully supports self-trained and fine-tuned MedGemma models** (both **4B** and **27B** multimodal) based on the **Gemma 3 architecture**.

- You can train or fine-tune MedGemma 4B / 27B on your own dataset (e.g. mammography, X-ray, CT, pathology) on Google Colab, Kaggle, or any GPU cloud.
- Convert the trained model to **GGUF** format (8-bit or 16-bit quantization).
- Place the `.gguf` model brain **and** the matching `mmproj` vision file in the same folder.
- Connect that folder in the app — Clinora detects the model from the **GGUF header**, not from fixed file sizes or names.
- File size may differ from public models — this is expected and fully supported.
- **Only MedGemma 4B / 27B multimodal models** are accepted. Any other model family is rejected with a clear red warning.

This makes Clinora ideal for hospitals, research labs, and students who want to run their own specialized medical models completely offline.

---

## 3. App Screenshots

Below are real screenshots from the running Clinora application.  
They show the complete user flow — from model connection to structured medical reports.

| Step | Description | Preview |
| :--- | :--- | :--- |
| **1. Model Folder Re-link** | When the model folder is moved or deleted, Clinora shows a clear dialog so you can reconnect it. | <img src="screenshots/01-relink-dialog.png" alt="Relink Dialog" width="750" /> |
| **2. Model Menu** | Choose model size (4B / 27B), quantization (8-bit / 16-bit), and CPU or GPU. | <img src="screenshots/02-model-menu.png" alt="Model Menu" width="750" /> |
| **2a. Model Selection** | Model Selection option appears only when both 4B and 27B models are available. | <img src="screenshots/02a-model-selection.png" alt="Model Selection" width="750" /> |
| **2b. About Screen** | Application information and version details. | <img src="screenshots/02b-about.png" alt="About Screen" width="750" /> |
| **2c. Model Selection Control** | Easy control to switch between loaded models. | <img src="screenshots/02c-msel-control.png" alt="Model Selection Control" width="750" /> |
| **2d. MedGemma Only Mode** | App strictly accepts only MedGemma models and rejects others. | <img src="screenshots/02d-only-medgemma.png" alt="MedGemma Only" width="750" /> |
| **3. Memory Menu** | Shows current memory status and requirements. | <img src="screenshots/03-memory-menu.png" alt="Memory Menu" width="750" /> |
| **3b. Low Memory Warning** | Clear red warning when free RAM is not enough for the selected model. | <img src="screenshots/03b-red-warning.png" alt="Red Warning" width="750" /> |
| **3c. Hardware Notice** | Warning when CPU or GPU is not available on the current system. | <img src="screenshots/03c-no-cpu.png" alt="No CPU Warning" width="750" /> |
| **4. Plain Text Answer** | Normal direct answer when only text or non-radiology documents are given. | <img src="screenshots/04-plain-answer.png" alt="Plain Answer" width="750" /> |
| **4b. Radiology Chip** | Images are automatically detected as radiology or non-radiology. | <img src="screenshots/04b-radiology-chip.png" alt="Radiology Chip" width="750" /> |
| **4c. Structured Report** | Full medical report format (Findings, Impression, etc.) when radiology images are present. | <img src="screenshots/04c-report-cards.png" alt="Report Cards" width="750" /> |
| **5. Report Export** | Download the complete report as a professional PDF. | <img src="screenshots/05-report-dialog.png" alt="Report Dialog" width="750" /> |
| **6. Camera Capture** | Capture photos directly from the device camera and send them for analysis. | <img src="screenshots/06-camera.png" alt="Camera Capture" width="750" /> |
| **7. Update Notice** | Automatic check for new versions via GitHub Releases. | <img src="screenshots/07-update-notice.png" alt="Update Notice" width="750" /> |
| **8. Theme Settings** | Light and dark theme support. | <img src="screenshots/08-theme.png" alt="Theme Settings" width="750" /> |

---

## 4. Recommended Folder Structure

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

## 5. Installation Steps

### Windows
1. Download the installer from the table above (prefer **with-WebView2**).
2. Run the installer.
3. Choose install location (default: `C:\Program Files\Clinora`).
4. Select CPU or GPU.
5. Select the folder that contains your model files.
6. Finish and launch Clinora.

### Linux
1. Download AppImage / `.deb` / `.rpm` from the table above (or use the terminal commands).
2. Install the package (or make AppImage executable: `chmod +x Clinora_*.AppImage`).
3. Launch the app → **Model → Change Model Folder** and select your models folder.

---

## 6. First Launch

1. Open Clinora.
2. If the model folder is missing or moved, the app shows:  
   **“Backend model files not found”** → click **Browse** and select the correct folder.
3. Go to **Model** menu and choose:
   - Model (4B / 27B)
   - Quantization (8-bit / 16-bit)
   - CPU or GPU
4. Start chatting. Use the **+** button to attach files or take a photo.

---

## Features

- Fully offline medical chat and report generation
- Supports **MedGemma 4B** and **MedGemma 27B** multimodal models (Gemma 3 architecture)
- Supports **8-bit** and **16-bit** quantization independently
- **Self-trained / fine-tuned MedGemma models fully supported**
- Dual model loading (4B + 27B) with free-RAM safety checks
- Chat interface with “+” attachment button + Camera
- Accepts PDF (any source), DOCX, CSV, TXT, and common image formats
- Structured medical report (Findings / Impression / Recommendations) when radiology images are present
- Downloadable PDF report
- Model folder re-link if moved/deleted
- Hardware detection with clear red warnings
- Secure local model serving

### System Requirements (Installed RAM)

| Model              | 8-bit     | 16-bit    |
|--------------------|-----------|-----------|
| MedGemma 4B        | 12 GB     | 24 GB     |
| MedGemma 27B       | 64 GB     | 96 GB     |

### Dual Model Free RAM Requirements

| Already Loaded | Trying to Load       | Free RAM Required |
|----------------|----------------------|-------------------|
| 27B            | 4B (8-bit)           | 12 GB            |
| 27B            | 4B (16-bit)          | 16 GB            |
| 4B             | 27B (8-bit)          | 48 GB            |
| 4B             | 27B (16-bit)         | 64 GB            |

---

## License

Licensed under the **Apache License 2.0**.
