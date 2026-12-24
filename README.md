# Clinora

**Fully offline medical AI desktop application** powered by MedGemma 4B & 27B multimodal models.

Clinora runs completely offline after installation. You download the model files yourself and point the app at the folder. The app never downloads anything.

- **Windows**: Professional signed installers (slim + WebView2-bundled)
- **Linux**: AppImage, .deb, and .rpm packages
- Built with Tauri 2 (Rust) + TypeScript + llama.cpp

---

## 1. Download App (Windows & Linux)

Go to the latest **Releases** page and download the installer for your system:

| Platform | File | Description | Download |
|----------|------|-------------|----------|
| **Windows** | `Clinora-Setup-*-slim.exe` | Slim installer (requires WebView2 already installed) | [Releases](../../releases) |
| **Windows** | `Clinora-Setup-*-with-WebView2.exe` | Recommended – includes WebView2 runtime | [Releases](../../releases) |
| **Linux** | `Clinora-*.AppImage` | Universal AppImage (most distributions) | [Releases](../../releases) |
| **Linux** | `Clinora_*.deb` | For Ubuntu / Debian / Linux Mint / Pop!_OS | [Releases](../../releases) |
| **Linux** | `Clinora-*.rpm` | For Fedora / RHEL / CentOS / AlmaLinux / Rocky | [Releases](../../releases) |

> **Tip:** Prefer the **with-WebView2** Windows installer on clean Windows 10 / LTSC machines.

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

### Alternative Repositories (if kelkalot is rate-limited)

| Source | 8-bit Model | 16-bit Model | mmproj |
|--------|-------------|--------------|--------|
| [unsloth/medgemma-4b-it-GGUF](https://huggingface.co/unsloth/medgemma-4b-it-GGUF) | `medgemma-4b-it-Q8_0.gguf` | `medgemma-4b-it-BF16.gguf` | `mmproj-F16.gguf` |
| [mradermacher/medgemma-4b-it-GGUF](https://huggingface.co/mradermacher/medgemma-4b-it-GGUF) | `medgemma-4b-it.Q8_0.gguf` | `medgemma-4b-it.f16.gguf` | `medgemma-4b-it.mmproj-f16.gguf` |

For **MedGemma 27B**, use:  
[unsloth/medgemma-27b-it-GGUF](https://huggingface.co/unsloth/medgemma-27b-it-GGUF)

---

## 3. Recommended Folder Structure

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

You can also point the app at a single `4b` or `27b` folder.

---

## 4. Installation Steps

### Windows
1. Download the installer from the [Releases](../../releases) page (prefer `-with-WebView2`).
2. Run the installer.
3. Choose install location (default: `C:\Program Files\Clinora`).
4. Select CPU or GPU.
5. Select the folder that contains your model files.
6. Finish and launch Clinora.

### Linux
1. Download AppImage / `.deb` / `.rpm` from the [Releases](../../releases) page.
2. Install the package (or make AppImage executable).
3. Launch the app → **Model → Change Model Folder** and select your models folder.

---

## 5. First Launch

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
- Supports **MedGemma 4B** and **MedGemma 27B** multimodal models
- Supports **8-bit** and **16-bit** quantization independently
- Dual model loading (4B + 27B) with free-RAM safety checks
- Chat interface with “+” attachment button + Camera
- Accepts PDF (any source), DOCX, CSV, TXT, and common image formats
- Structured medical report (Findings / Impression / Recommendations) when radiology images are present
- Downloadable PDF report
- Model folder re-link if moved/deleted
- Hardware detection with clear red warnings
- Support for self-trained / fine-tuned MedGemma models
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
