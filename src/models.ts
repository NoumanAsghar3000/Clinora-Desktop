// The rules of the Model Selection / Model menu, in one pure place (unit-tested):
//  * MedGemma 27B and 4B can be loaded TOGETHER, each in its own precision (8-bit / 16-bit) and independently of CPU / GPU;
//  * a model that is loaded in one precision is never switched to the other directly: it has to be UNLOADED first;
//  * a choice that does not meet the memory table (alone, or - when the other model stays loaded - together with it) is disabled with a red reason.
// The native shell enforces the same rules; this module only decides what the window offers.
export type Family = "4b" | "27b";
export type Quant = "8bit" | "16bit";
export interface Option { model: Family; quant: Quant; label: string; required_gb: number; memory_ok: boolean; installed: boolean; file: string; multimodal: boolean }
export interface Loaded { model: Family; quant: Quant; label: string; quant_tag: string; compute: string; state: "loading" | "ready" | "idle"; multimodal: boolean; file: string }

export const FAMILIES: Family[] = ["4b", "27b"];
export const QUANTS: Quant[] = ["8bit", "16bit"];
export const QUANT_LABEL: Record<Quant, string> = { "8bit": "8-bit", "16bit": "16-bit" };
export const famLabel = (f: Family) => `MedGemma ${f.toUpperCase()}`;

export const hasFamily = (opts: Option[], f: Family) => opts.some((o) => o.model === f && o.installed);
/** The Model Selection control of the chat window is shown ONLY when both models are available in the model folder. */
export const bothAvailable = (opts: Option[]) => hasFamily(opts, "4b") && hasFamily(opts, "27b");

export interface Choice {
  /** "use": already loaded in exactly this precision (select it / wake it);  "load": can be loaded now;  "none": not possible now */
  action: "use" | "load" | "none";
  disabled: boolean;
  note: string;
  red: boolean;
}

/** What can the user do with this exact choice right now? */
export function choiceState(opts: Option[], loaded: Loaded[], totalGb: number, model: Family, quant: Quant): Choice {
  const here = loaded.find((l) => l.model === model);
  if (here) {
    if (here.quant === quant) return { action: "use", disabled: false, note: here.state === "idle" ? "Loaded - unloaded to free memory, reloads when used" : here.state === "loading" ? "Loading..." : "Loaded", red: false };
    return { action: "none", disabled: true, note: `${famLabel(model)} is loaded in ${QUANT_LABEL[here.quant]}. Unload it first, then load ${QUANT_LABEL[quant]}.`, red: false };
  }
  const o = opts.find((x) => x.model === model && x.quant === quant);
  if (!o || !o.installed) return { action: "none", disabled: true, note: "Not found in the model folder", red: false };
  if (!o.memory_ok) return { action: "none", disabled: true, note: `Needs ${o.required_gb} GB of memory (${o.label}); this computer has ${totalGb} GB`, red: true };
  const others = loaded.filter((l) => l.model !== model);
  if (others.length) {
    const need = o.required_gb + others.reduce((sum, l) => sum + (opts.find((x) => x.model === l.model && x.quant === l.quant)?.required_gb ?? 0), 0);
    if (totalGb < need) return { action: "none", disabled: true, note: `Both models together need ${need} GB of memory (${o.label} + ${others.map((l) => l.label).join(" + ")}); this computer has ${totalGb} GB. Unload the other model first.`, red: true };
  }
  return { action: "load", disabled: false, note: "", red: false };
}

/** The precision a click on a model name loads: the preferred one when possible, else the other. */
export function bestQuant(opts: Option[], loaded: Loaded[], totalGb: number, model: Family, pref: string): Quant | null {
  const here = loaded.find((l) => l.model === model); if (here) return here.quant;
  const order: Quant[] = pref === "16bit" ? ["16bit", "8bit"] : ["8bit", "16bit"];
  return order.find((q) => choiceState(opts, loaded, totalGb, model, q).action === "load") ?? null;
}
