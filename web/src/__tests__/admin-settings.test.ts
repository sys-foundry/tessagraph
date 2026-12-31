/** Administration: the changes in words, what is refused, and what is written. */
import { beforeEach, describe, expect, it, vi } from "vitest";
import { api, routing } from "../api";
import { refreshAll, store } from "../store";
import { admin, applySettings, cancelSettings, changes, differences, idFrom, loadSettings, newAttr, refusal, type Draft } from "../admin/settings";

const server = vi.hoisted(() => ({
  settings: { name: "ACME", accent: "blue", accents: ["blue", "plum"] },
  schema: {
    types: [{ id: "risk", label: "Risk", prefix: "RSK", attrs: [{ id: "level", label: "Level", type: "text", options: [], target: "", required: false, default: "", help: "", column: false }] }],
    links: [{ id: "covers", label: "Covers", from: "testcase", to: "requirement" }],
    branding: { paper: "a4" },
    counts: { risk: 3 },
  },
  workflow: { default: { draft: ["approved"], approved: ["draft"] }, types: { risk: { own: false, map: {} } } },
}));

vi.mock("../store", () => ({
  store: { projectId: "p1", boot: { docs: [], kinds: [] } },
  refreshAll: vi.fn(async () => {}),
  loadProjects: vi.fn(async () => {}),
}));

const clone = <T>(v: T): T => JSON.parse(JSON.stringify(v)) as T;
const pristine = clone(server);

beforeEach(async () => {
  Object.assign(server, clone(pristine));
  vi.restoreAllMocks();
  vi.spyOn(api, "settings").mockImplementation(async () => clone(server.settings) as never);
  vi.spyOn(api, "schema").mockImplementation(async () => clone(server.schema) as never);
  vi.spyOn(api, "workflow").mockImplementation(async () => clone(server.workflow) as never);
  vi.spyOn(api, "doctypes").mockResolvedValue({ types: [], templates: [] });
  for (const call of ["putSchema", "putWorkflow", "putSettings"] as const) vi.spyOn(api, call).mockResolvedValue(undefined as never);
  admin.applied = false;
  await loadSettings();
});

const draft = (): Draft => admin.draft as Draft;

describe("administration settings", () => {
  it("names each change", () => {
    expect(changes.value).toEqual([]);
    draft().name = "Brakes";
    draft().schema.types[0]?.attrs.push(newAttr("Probability", "enum", ["low"], ["level"]));
    draft().workflow.draft = [];
    draft().own.risk = { draft: ["approved"], approved: [] };
    expect(changes.value).toEqual([
      "Project renamed “Brakes”",
      "Risk: new field “Probability”",
      "Draft to Approved no longer allowed",
      "Risk: its own life cycle",
      "Risk: Approved to Draft no longer allowed",
    ]);
    expect(differences(draft(), draft())).toEqual([]);
  });

  it("says why it cannot be applied, and writes nothing", async () => {
    draft().name = " ";
    expect(refusal.value).toBe("The project needs a name.");
    await applySettings();
    expect(api.putSettings).not.toHaveBeenCalled();
  });

  it("writes only the part that changed", async () => {
    draft().accent = "plum";
    await applySettings();
    expect(api.putSettings).toHaveBeenCalledWith({ name: "ACME", accent: "plum" }, "/api");
    expect(api.putSchema).not.toHaveBeenCalled();
    expect(api.putWorkflow).not.toHaveBeenCalled();
    expect(admin.applied).toBe(true);
  });

  it("never overwrites what someone else changed, even when asked twice", async () => {
    draft().accent = "plum";
    server.settings.name = "Changed by a colleague";
    await applySettings();
    await applySettings();
    expect(api.putSettings).not.toHaveBeenCalled();
    expect(admin.error).toContain("Someone else");
    cancelSettings();
    await vi.waitFor(() => expect(draft().name).toBe("Changed by a colleague"));
    expect(admin.error).toBe("");
  });

  it("keeps what someone else changed while a save failed, when it is tried again", async () => {
    draft().accent = "plum";
    vi.mocked(api.putSettings).mockImplementationOnce(async () => {
      server.schema.types[0]!.attrs.push(newAttr("Theirs", "text", [], []) as never);
      throw new Error("HTTP 503: busy");
    });
    await applySettings();
    expect(admin.error).toContain("busy");
    expect(changes.value).toEqual(["Main colour: plum"]);
    await applySettings();
    expect(api.putSchema).not.toHaveBeenCalled();
    expect(admin.error).toContain("Someone else");
  });

  it("does not write again the parts saved before a failure", async () => {
    draft().accent = "plum";
    draft().workflow.draft = [];
    vi.mocked(api.putWorkflow).mockImplementation(async (body) => {
      Object.assign(server.workflow, { default: clone(body.default) });
      return {};
    });
    vi.mocked(api.putSettings).mockRejectedValueOnce(new Error("HTTP 503: busy"));
    await applySettings();
    expect(changes.value).toEqual(["Main colour: plum"]);
    await applySettings();
    expect(api.putWorkflow).toHaveBeenCalledTimes(1);
    expect(api.putSettings).toHaveBeenCalledTimes(2);
    expect(admin.applied).toBe(true);
  });

  it("writes everything in the project that was open when it started", async () => {
    routing.projectId = "p1";
    draft().accent = "plum";
    draft().workflow.draft = [];
    vi.mocked(api.putWorkflow).mockImplementationOnce(async () => {
      store.projectId = routing.projectId = "p2";
      return {};
    });
    await applySettings();
    expect(vi.mocked(api.putWorkflow).mock.calls[0]?.[1]).toBe("/api/p/p1");
    expect(vi.mocked(api.putSettings).mock.calls[0]?.[1]).toBe("/api/p/p1");
    expect(admin.applied).toBe(false);
    store.projectId = "p1";
    routing.projectId = "";
  });

  it("ignores a slow answer to an earlier reading", async () => {
    let late: (v: never) => void = () => {};
    vi.mocked(api.settings).mockImplementationOnce(() => new Promise((done) => (late = done)));
    const first = loadSettings();
    await loadSettings();
    draft().name = "Typed since";
    late(clone(server.settings) as never);
    await first;
    expect(draft().name).toBe("Typed since");
  });

  it("does not take a page that cannot be updated for a save that failed", async () => {
    draft().accent = "plum";
    vi.mocked(api.putSettings).mockImplementationOnce(async (body) => void Object.assign(server.settings, body) as never);
    vi.mocked(refreshAll).mockRejectedValueOnce(new Error("no answer"));
    await applySettings();
    expect(changes.value).toEqual([]);
    expect(admin.error).toBe("Everything was saved, but the page could not be updated: no answer");
  });

  it("makes an identifier from a name", () => {
    expect(idFrom("Safety goal", [])).toBe("safety_goal");
    expect(idFrom("Évaluation n°2", [])).toBe("evaluation_n_2");
    expect(idFrom("Risk", ["risk", "risk_2"])).toBe("risk_3");
    expect(idFrom("!!", [])).toBe("item");
  });
});
