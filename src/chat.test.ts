import { test } from "node:test";
import assert from "node:assert/strict";
import { buildMessages, systemPrompt, type Turn } from "./chat.ts";

const roles = (m: { role: string }[]) => m.map((x) => x.role);

test("trimming old turns never leaves an assistant turn first (the chat template rejects that with HTTP 500)", () => {
  // the assistant answer is exactly as long as the remaining budget, so only IT survives the trimming
  const h: Turn[] = [{ role: "user", text: "hi" }, { role: "assistant", text: "A".repeat(5000) }];
  const r = roles(buildMessages(h, "q", [], 100));
  assert.deepEqual(r, ["system", "user"]);
});

test("user/assistant turns keep alternating after trimming at any point", () => {
  for (const n of [1, 50, 400, 1500, 1990, 1999, 2500]) {
    const h: Turn[] = [];
    for (let i = 0; i < 6; i++) h.push({ role: "user", text: "u".repeat(n) }, { role: "assistant", text: "a".repeat(n) });
    const r = roles(buildMessages(h, "next question", [], 100)).slice(1);      // without the system message
    assert.equal(r[0], "user", `n=${n}: ${r.join(",")}`);
    r.forEach((x, i) => assert.equal(x, i % 2 === 0 ? "user" : "assistant", `n=${n}: ${r.join(",")}`));
    assert.equal(r[r.length - 1], "user");
  }
});

test("a short conversation is sent whole", () => {
  const h: Turn[] = [{ role: "user", text: "a" }, { role: "assistant", text: "b" }];
  assert.deepEqual(roles(buildMessages(h, "c", [], 8192)), ["system", "user", "assistant", "user"]);
});

const sys = (m: { role: string; content: unknown }[]) => String(m[0].content);

test("plain mode forbids the report layout; report mode demands exactly the three sections", () => {
  const plain = sys(buildMessages([], "What does a high ESR mean?", [], 8192, "plain"));
  assert.match(plain, /do NOT write a medical report/); assert.match(plain, /do not use the headings Findings, Impression or Recommendations/);
  assert.doesNotMatch(plain, /EXACTLY these markdown sections/);
  const rep = sys(buildMessages([], "Review this", [], 8192, "report"));
  assert.match(rep, /## Findings/); assert.match(rep, /## Impression/); assert.match(rep, /## Recommendations/); assert.match(rep, /radiology image/);
  assert.notEqual(systemPrompt("plain"), systemPrompt("report"));
});
test("the default (no mode given) is a normal answer, never a report", () => { assert.doesNotMatch(sys(buildMessages([], "hi", [], 8192)), /EXACTLY these markdown sections/); });
test("documents are sent as text in plain mode and page images are sent as images", () => {
  const att = { id: "1", name: "labs.csv", label: "CSV", kind: "document" as const, radiology: false, thumb: "", images: ["data:image/jpeg;base64,AA"], text: "age,glucose\n40,101", warn: "" };
  const m = buildMessages([], "interpret", [att], 8192, "plain");
  const u = m[m.length - 1].content as { type: string; text?: string }[];
  assert.equal(Array.isArray(u), true); assert.match(String(u[0].text), /--- Attached file: labs.csv ---[\s\S]*glucose/); assert.equal(u[1].type, "image_url");
});
