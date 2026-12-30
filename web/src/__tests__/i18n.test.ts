/** v0.1.21 — UI i18n: English keys, identity mapping, safe fallback. */
import { describe, it, expect } from "vitest";
import { t, currentLocale } from "../i18n";

describe("i18n", () => {
  it("returns a known key unchanged (English UI)", () => {
    expect(t("New project")).toBe("New project");
  });

  it("fallback: raw English key when absent from the catalogue", () => {
    expect(t("key that does not exist")).toBe("key that does not exist");
  });

  it("default locale: en", () => {
    expect(currentLocale()).toBe("en");
  });
});
