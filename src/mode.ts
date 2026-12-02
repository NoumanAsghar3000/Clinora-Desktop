// The output-format rule, in one place (pure, unit-tested):
//   text only                          -> plain direct answer
//   documents only (PDF, DOCX, CSV...) -> plain direct answer
//   text + documents                   -> plain answer based on the data
//   radiology image(s) present         -> full structured medical report (Findings, Impression, Recommendations)
export type AnswerMode = "report" | "plain";
export interface ModeInput { kind: "image" | "document" | "text"; radiology: boolean; images: string[] }
export const answerMode = (atts: ModeInput[]): AnswerMode => (atts.some((a) => a.kind === "image" && a.radiology && a.images.length > 0) ? "report" : "plain");
