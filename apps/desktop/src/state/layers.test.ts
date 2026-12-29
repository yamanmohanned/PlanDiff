import { describe, expect, it } from "vitest";
import { choicesFor, filterRows, layerRows, sameChoices } from "./layers";

const info = {
  original: [{ name: "WALLS", visible_by_default: true }, { name: "OLD", visible_by_default: true }, { name: "NOTES", visible_by_default: false }],
  revised: [{ name: "WALLS", visible_by_default: true }, { name: "NOTES", visible_by_default: true }, { name: "FURNITURE", visible_by_default: true }],
  chosen: [],
};

describe("PDF layers", () => {
  it("lists each name once with each file's default", () => {
    const rows = layerRows(info);
    expect(rows.map((r) => r.name)).toEqual(["WALLS", "NOTES", "FURNITURE", "OLD"]);
    expect(rows.find((r) => r.name === "OLD")).toEqual({ name: "OLD", original: true, revised: null, visible: true });
    expect(rows.find((r) => r.name === "FURNITURE")!.original).toBeNull();
  });

  it("sends nothing when the draft matches the files", () => {
    expect(choicesFor(layerRows(info, { WALLS: true }))).toEqual([]);
  });

  it("keeps a choice when the two files disagree on the default", () => {
    // NOTES is off in the original, on in the revised: no choice yet, so neither state is shown as chosen.
    expect(layerRows(info).find((r) => r.name === "NOTES")!.visible).toBeNull();
    expect(choicesFor(layerRows(info))).toEqual([]);
    // Showing it must still be sent, because the original hides it.
    expect(choicesFor(layerRows(info, { NOTES: true }))).toEqual([{ name: "NOTES", visible: true }]);
  });

  it("turns layers off and sorts by name", () => {
    const c = choicesFor(layerRows(info, { WALLS: false, FURNITURE: false, NOTES: false }));
    expect(c).toEqual([{ name: "FURNITURE", visible: false }, { name: "NOTES", visible: false }, { name: "WALLS", visible: false }]);
  });

  it("starts from the saved choices and compares them without order", () => {
    const rows = layerRows({ ...info, chosen: [{ name: "WALLS", visible: false }] });
    expect(rows[0].visible).toBe(false);
    // "File defaults" (null) overrides the saved choice.
    expect(choicesFor(layerRows({ ...info, chosen: [{ name: "WALLS", visible: false }] }, { WALLS: null }))).toEqual([]);
    expect(sameChoices([{ name: "A", visible: true }, { name: "B", visible: false }], [{ name: "B", visible: false }, { name: "A", visible: true }])).toBe(true);
    expect(sameChoices([{ name: "A", visible: true }], [{ name: "A", visible: false }])).toBe(false);
  });

  it("filters by name", () => {
    expect(filterRows(layerRows(info), " not").map((r) => r.name)).toEqual(["NOTES"]);
  });
});
