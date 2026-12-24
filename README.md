# Clinora

**Fully offline medical AI desktop application** powered by MedGemma 4B & 27B multimodal models.

Clinora runs completely offline after installation. You download the model files yourself and point the app at the folder. The app never downloads anything.

- **Windows**: Professional signed installers (slim + WebView2-bundled)
- **Linux**: AppImage, .deb, and .rpm packages
- Built with Tauri 2 (Rust) + TypeScript + llama.cpp

---

## Features

- Fully offline medical chat and report generation
- Supports **MedGemma 4B** and **MedGemma 27B** multimodal models
- Supports **8-bit** and **16-bit** quantization independently
- Dual model loading (4B + 27B) with free-RAM safety checks
- Chat interface with “+” attachment button
- Camera capture support
- Accepts PDF (any source), DOCX, CSV, TXT, and common image formats (JPG, PNG, WEBP, TIFF, HEIC, AVIF, etc.)
- Intelligent output rules:
  - Structured medical report (**Findings / Impression / Recommendations**) when radiology images are present
  - Normal direct answers for text-only or non-radiology documents
- Downloadable PDF report (includes original question + images)
- Model folder selection with automatic re-link if the folder is moved or deleted
- Hardware detection with clear red warnings (CPU/GPU availability + RAM requirements)
- Support for self-trained / fine-tuned MedGemma models (GGUF format)
- Secure local model serving
- Auto-update check via GitHub Releases

---

## System Requirements

### Single Model (Installed RAM)

| Model              | 8-bit     | 16-bit    |
|--------------------|-----------|-----------|
| MedGemma 4B        | 12 GB     | 24 GB     |
| MedGemma 27B       | 64 GB     | 96 GB     |

### Dual Model Loading (Free RAM required when one model is already loaded)

| Already Loaded     | Trying to Load       | Minimum Free RAM Required |
|--------------------|----------------------|---------------------------|
| MedGemma 27B       | MedGemma 4B (8-bit)  | 12 GB Free RAM           |
| MedGemma 27B       | MedGemma 4B (16-bit) | 16 GB Free RAM           |
| MedGemma 4B        | MedGemma 27B (8-bit) | 48 GB Free RAM           |
| MedGemma 4B        | MedGemma 27B (16-bit)| 64 GB Free RAM           |

---

## 1. Download Model Files (Important)

You must download **both** the model brain (`.gguf`) **and** the matching vision projector (`mmproj`) file.  
Keep both files in the **same folder**.

### Recommended: MedGemma 4B (from kelkalot)

#### 8-bit (Recommended for most users)

| File | Size | Direct Download |
|------|------|-----------------|
| **Model Brain** (`medgemma-4b-it-Q8_0.gguf`) | ~4.13 GB | [Download 8-bit Model](https://huggingface.co/kelkalot/medgemma-4b-it-GGUF/resolve/main/medgemma-4b-it-Q8_0.gguf) |
| **Vision Projector** (`mmproj-medgemma-4b-it-Q8_0.gguf`) | ~591 MB | [Download 8-bit mmproj](https://huggingface.co/kelkalot/medgemma-4b-it-GGUF/resolve/main/mmproj-medgemma-4b-it-Q8_0.gguf) |

**Instructions for 8-bit:**
1. Download **both** files above.
2. Put them together in one folder (example: `D:\models\4b\`).
3. Both files are **required**. The app will not analyze images without the `mmproj` file.

#### 16-bit (Higher quality, needs more RAM)

| File | Size | Direct Download |
|------|------|-----------------|
| **Model Brain** (`medgemma-4b-it-F16.gguf`) | ~7.77 GB | [Download 16-bit Model](https://huggingface.co/kelkalot/medgemma-4b-it-GGUF/resolve/main/medgemma-4b-it-F16.gguf) |
| **Vision Projector** (`mmproj-medgemma-4b-it-F16.gguf`) | ~851 MB | [Download 16-bit mmproj](https://huggingface.co/kelkalot/medgemma-4b-it-GGUF/resolve/main/mmproj-medgemma-4b-it-F16.gguf) |

**Instructions for 16-bit:**
1. Download **both** files above.
2. Put them together in one folder (example: `D:\models\4b\`).
3. Both files are **required**.

> **Note:** You can keep 8-bit and 16-bit files in the same folder. The app will let you choose which one to load.

### Alternative Sources (if needed)

- **Unsloth 4B**: [unsloth/medgemma-4b-it-GGUF](https://huggingface.co/unsloth/medgemma-4b-it-GGUF)
- **mradermacher 4B**: [mradermacher/medgemma-4b-it-GGUF](https://huggingface.co/mradermacher/medgemma-4b-it-GGUF)

For **MedGemma 27B**, use:
- [unsloth/medgemma-27b-it-GGUF](https://huggingface.co/unsloth/medgemma-27b-it-GGUF)

---

## 2. Recommended Folder Structure

```
models\
  4b\
    medgemma-4b-it-Q8_0.gguf
    mmproj-medgemma-4b-it-Q8_0.gguf
    (optional) medgemma-4b-it-F16.gguf
    (optional) mmproj-medgemma-4b-it-F16.gguf
  27b\
    medgemma-27b-it-Q8_0.gguf
    mmproj-F16.gguf
```

You can also point the app at a single `4b` or `27b` folder.

---

## 3. Installation Steps

### Windows
1. Download the latest installer from the [Releases](../../releases) page.
2. Run the installer (prefer the `-with-WebView2` version on clean Windows 10/LTSC machines).
3. Choose install location (default: `C:\Program Files\Clinora`).
4. Select CPU or GPU.
5. Select the folder that contains your model files.
6. Finish installation and launch Clinora.

### Linux
1. Download the AppImage, `.deb`, or `.rpm` from the [Releases](../../releases) page.
2. Install the package (or make the AppImage executable).
3. Launch the app and select your model folder via **Model → Change Model Folder**.

---

## 4. First Launch

1. Open Clinora.
2. If the model folder is not set or was moved, the app shows:  
   **“Backend model files not found”** → click **Browse** and select the correct folder.
3. Go to **Model** menu and choose:
   - Model (4B / 27B)
   - Quantization (8-bit / 16-bit)
   - CPU or GPU
4. Start chatting. Use the **+** button to attach files or take a photo.

---

## 5. Important Rules

- Only **MedGemma 4B** and **MedGemma 27B** multimodal models in **8-bit or 16-bit** are supported.
- Self-trained / fine-tuned MedGemma models are accepted (header-based detection).
- Other AI models are rejected with a clear red warning.
- To switch between 8-bit and 16-bit of the same model, you must **Unload** first.
- When both 4B and 27B are available, a **Model Selection** control appears in the chat.

---

## 6. License

Licensed under the **Apache License 2.0**.

---

## 7. Notes

- The app has been tested and is working properly with models downloaded from the kelkalot repository.
- Model files stay completely on your disk/USB. Nothing is uploaded.
- For troubleshooting model files, use the included tool:  
  `mg-probe doctor --dir <your-models-folder>`
