import { describe, expect, it } from "vitest";
import type { ChangeRecord } from "../contracts";
import { reviewHistory, reviewers } from "./history";

function rec(id: string, events: [number, string, string, string][], comments: [number, string, string][]): ChangeRecord {
  return {
    id,
    review_history: events.map(([at_ms, author, from, to]) => ({ at_ms, author, from, to })),
    comments: comments.map(([created_at_ms, author, text]) => ({ created_at_ms, author, text })),
  } as unknown as ChangeRecord;
}

describe("review history", () => {
  const changes = [
    rec("a", [[30, "Rana", "pending", "confirmed"], [90, "Omar", "confirmed", "resolved"]], [[30, "Rana", "checked"]]),
    rec("b", [[10, "Omar", "pending", "dismissed"]], []),
    rec("c", [], [[30, "Omar", "why?"]]),
  ];
  it("lists every event and comment oldest first with change numbers", () => {
    const h = reviewHistory(changes);
    expect(h).toHaveLength(5);
    expect(h.map((e) => [e.atMs, e.number, e.kind])).toEqual([
      [10, 2, "status"], [30, 1, "status"], [30, 1, "comment"], [30, 3, "comment"], [90, 1, "status"],
    ]);
    expect(h[4]).toMatchObject({ changeId: "a", from: "confirmed", to: "resolved", author: "Omar" });
  });
  it("lists reviewers once, sorted", () => {
    expect(reviewers(reviewHistory(changes))).toEqual(["Omar", "Rana"]);
    expect(reviewHistory([])).toEqual([]);
  });
});
