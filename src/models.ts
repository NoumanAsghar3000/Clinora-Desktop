// The rules of the Model Selection / Model menu, in one pure place (unit-tested):
//  * MedGemma 27B and 4B can be loaded TOGETHER, each in its own precision (8-bit / 16-bit) and independently of CPU / GPU;
//  * a model that is loaded in one precision is never switched to the other directly: it has to be UNLOADED first;
//  * a choice that does not meet the memory table is disabled with a red reason; a SECOND model (the other one is already loaded) also needs FREE RAM:
//    MedGemma 4B next to a loaded 27B: 8-bit 12 GB, 16-bit 16 GB; MedGemma 27B next to a loaded 4B: 8-bit 48 GB, 16-bit 64 GB.
// The native shell enforces the same rules; this module only decides what the window offers.
export type Family = "4b" | "27b";
export type Quant = "8bit" | "16bit";
export interface Option { model: Family; quant: Quant; label: string; required_gb: number; memory_ok: boolean; installed: boolean; file: string; multimodal: boolean }
export interface Loaded { model: Family; quant: Quant; label: string; quant_tag: string; compute: string; state: "loading" | "ready" | "idle"; multimodal: boolean; file: string }

export const FAMILIES: Family[] = ["4b", "27b"];
export const QUANTS: Quant[] = ["8bit", "16bit"];
export const QUANT_LABEL: Record<Quant, string> = { "8bit": "8-bit", "16bit": "16-bit" };
/** FREE RAM (GB) a second model needs while the other one is loaded. */
export const SECOND_MODEL_FREE_GB: Record<Family, Record<Quant, number>> = { "4b": { "8bit": 12, "16bit": 16 }, "27b": { "8bit": 48, "16bit": 64 } };
export const secondModelWarning = (m: Family, q: Quant) => `At least ${SECOND_MODEL_FREE_GB[m][q]} GB free RAM is required to load ${famLabel(m)} in ${QUANT_LABEL[q]}.`;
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
export function choiceState(opts: Option[], loaded: Loaded[], totalGb: number, freeGb: number, model: Family, quant: Quant): Choice {
  const here = loaded.find((l) => l.model === model);
  if (here) {
    if (here.quant === quant) return { action: "use", disabled: false, note: here.state === "idle" ? "Loaded - unloaded to free memory, reloads when used" : here.state === "loading" ? "Loading..." : "Loaded", red: false };
    return { action: "none", disabled: true, note: `${famLabel(model)} is loaded in ${QUANT_LABEL[here.quant]}. Unload it first, then load ${QUANT_LABEL[quant]}.`, red: false };
  }
  const o = opts.find((x) => x.model === model && x.quant === quant);
  if (!o || !o.installed) return { action: "none", disabled: true, note: "Not found in the model folder", red: false };
  if (!o.memory_ok) return { action: "none", disabled: true, note: `Needs ${o.required_gb} GB of memory (${o.label}); this computer has ${totalGb} GB`, red: true };
  // a model that was unloaded to free memory does not occupy any: only the ones really in memory make this a "second" model
  if (loaded.some((l) => l.model !== model && l.state !== "idle") && freeGb < SECOND_MODEL_FREE_GB[model][quant]) return { action: "none", disabled: true, note: secondModelWarning(model, quant), red: true };
  return { action: "load", disabled: false, note: "", red: false };
}

/** The precision a click on a model name loads: the preferred one when possible, else the other. */
export function bestQuant(opts: Option[], loaded: Loaded[], totalGb: number, freeGb: number, model: Family, pref: string): Quant | null {
  const here = loaded.find((l) => l.model === model); if (here) return here.quant;
  const order: Quant[] = pref === "16bit" ? ["16bit", "8bit"] : ["8bit", "16bit"];
  return order.find((q) => choiceState(opts, loaded, totalGb, freeGb, model, q).action === "load") ?? null;
}
