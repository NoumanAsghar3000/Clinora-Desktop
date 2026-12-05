import { test } from "node:test";
import assert from "node:assert/strict";
import { bestQuant, bothAvailable, choiceState, hasFamily, type Loaded, type Option } from "./models.ts";

const REQ = { "4b8bit": 12, "4b16bit": 24, "27b8bit": 64, "27b16bit": 96 } as Record<string, number>;
const opts = (ram: number, present = ["4b8bit", "4b16bit", "27b8bit", "27b16bit"]): Option[] => ["4b8bit", "4b16bit", "27b8bit", "27b16bit"].map((k) => {
  const model = k.startsWith("4b") ? "4b" : "27b"; const quant = k.slice(model.length) as "8bit" | "16bit";
  return { model, quant, label: `MedGemma ${model.toUpperCase()} ${quant === "8bit" ? "8-bit" : "16-bit"}`, required_gb: REQ[k], memory_ok: ram >= REQ[k], installed: present.includes(k), file: "x.gguf", multimodal: true } as Option;
});
const ld = (model: "4b" | "27b", quant: "8bit" | "16bit", state: Loaded["state"] = "ready"): Loaded => ({ model, quant, label: `MedGemma ${model.toUpperCase()} ${quant}`, quant_tag: "Q8_0", compute: "cpu", state, multimodal: true, file: "x.gguf" });

test("the Model Selection control exists only when BOTH models are in the folder", () => {
  assert.equal(bothAvailable(opts(128)), true);
  assert.equal(bothAvailable(opts(128, ["4b8bit", "4b16bit"])), false);
  assert.equal(bothAvailable(opts(128, ["27b8bit"])), false);
  assert.equal(bothAvailable(opts(128, ["4b8bit", "27b16bit"])), true, "any precision of each counts");
  assert.equal(hasFamily(opts(8, []), "4b"), false);
});
test("RULE: a model loaded in 8-bit cannot be loaded in 16-bit directly (and the other way round): unload first", () => {
  for (const [have, want] of [["8bit", "16bit"], ["16bit", "8bit"]] as const) {
    const c = choiceState(opts(128), [ld("4b", have)], 128, "4b", want);
    assert.equal(c.disabled, true); assert.equal(c.action, "none"); assert.match(c.note, /Unload it first/);
  }
  assert.equal(choiceState(opts(128), [ld("4b", "8bit")], 128, "4b", "8bit").action, "use", "the loaded precision is simply used");
});
test("the OTHER model is independent: 27B can be 8-bit while 4B is 16-bit", () => {
  const c = choiceState(opts(128), [ld("27b", "8bit")], 128, "4b", "16bit");
  assert.equal(c.action, "load"); assert.equal(c.disabled, false);
});
test("both models together need the summed memory (red reason) and each alone the table value", () => {
  assert.equal(choiceState(opts(16), [], 16, "27b", "8bit").red, true);
  const together = choiceState(opts(80), [ld("27b", "8bit")], 80, "4b", "16bit");     // 64 + 24 = 88
  assert.equal(together.disabled, true); assert.equal(together.red, true); assert.match(together.note, /88 GB/);
  assert.equal(choiceState(opts(88), [ld("27b", "8bit")], 88, "4b", "16bit").action, "load");
  const noMem = choiceState(opts(8), [], 8, "4b", "8bit"); assert.match(noMem.note, /Needs 12 GB/);
});
test("a variant that is not in the folder cannot be chosen", () => {
  const c = choiceState(opts(128, ["4b8bit"]), [], 128, "27b", "8bit"); assert.equal(c.disabled, true); assert.match(c.note, /Not found/);
});
test("clicking a model name loads its preferred precision, or the other one when the preferred cannot be used", () => {
  assert.equal(bestQuant(opts(128), [], 128, "27b", "16bit"), "16bit");
  assert.equal(bestQuant(opts(70), [], 70, "27b", "16bit"), "8bit", "96 GB are not there: the 8-bit one is offered");
  assert.equal(bestQuant(opts(8), [], 8, "27b", "8bit"), null);
  assert.equal(bestQuant(opts(128), [ld("4b", "16bit")], 128, "4b", "8bit"), "16bit", "an already loaded model keeps its precision");
});
