// Is this image probably a radiology image (X-ray, CT, MRI, mammogram, ultrasound ...)? The answer decides the output format:
// radiology image present -> full structured report; otherwise a normal direct answer.
// No model is involved: a radiograph is (almost) grayscale on a mostly dark background, while a photographed or scanned document is mostly
// white paper and a clinical photo / microscopy slide / screenshot is coloured. The user can always correct the guess on the attachment chip.

export interface Stats { saturation: number; white: number; dark: number; mean: number }

/** Statistics over an RGBA buffer (sampled: at most ~40 000 pixels). */
export function imageStats(rgba: Uint8ClampedArray | Uint8Array, width: number, height: number): Stats {
  const n = width * height; const step = Math.max(1, Math.floor(n / 40000));
  let cnt = 0, sat = 0, white = 0, dark = 0, sum = 0;
  for (let p = 0; p < n; p += step) {
    const i = p * 4; const a = rgba[i + 3] / 255;
    const r = rgba[i] * a + 255 * (1 - a), g = rgba[i + 1] * a + 255 * (1 - a), b = rgba[i + 2] * a + 255 * (1 - a);     // transparent areas show as white paper
    const mx = Math.max(r, g, b), mn = Math.min(r, g, b); const lum = 0.299 * r + 0.587 * g + 0.114 * b;
    sat += mx ? (mx - mn) / mx : 0; sum += lum; if (lum > 215) white++; if (lum < 70) dark++; cnt++;
  }
  return cnt ? { saturation: sat / cnt, white: white / cnt, dark: dark / cnt, mean: sum / cnt } : { saturation: 0, white: 1, dark: 0, mean: 255 };
}

/** Radiology-like: nearly grayscale, not a white page, and either dark (typical X-ray / CT / MRI / mammogram background) or at least not bright. */
export function looksRadiologic(s: Stats): boolean {
  if (s.saturation > 0.12) return false;           // colour photo, microscopy, screenshot, coloured chart
  if (s.white > 0.45) return false;                // paper: scanned / photographed document, lab sheet, prescription
  return s.dark > 0.2 || s.mean < 130;
}

export const classifyRgba = (rgba: Uint8ClampedArray | Uint8Array, w: number, h: number) => looksRadiologic(imageStats(rgba, w, h));
