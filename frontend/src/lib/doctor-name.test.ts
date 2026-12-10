import { describe, expect, it } from "vitest";
import { specializationLabelForValue } from "@/pages/providers/model/specialization-labels";
import { doctorNameWithTitle } from "./doctor-name";

describe("doctorNameWithTitle", () => {
  it("puts the salutation stored in the name before the title", () => {
    expect(doctorNameWithTitle("Dr.", "Herr Thomas Michael Platzer")).toBe("Herr Dr. Thomas Michael Platzer");
    expect(doctorNameWithTitle("Prof. Dr.", "Frau Anna Weber")).toBe("Frau Prof. Dr. Anna Weber");
  });

  it("moves a salutation out of the title and never doubles it", () => {
    expect(doctorNameWithTitle("Prof. Dr. med. Herr", "Philipp Niemeyer")).toBe("Herr Prof. Dr. med. Philipp Niemeyer");
    expect(doctorNameWithTitle("Dr. Herr", "Herr Max Muster")).toBe("Herr Dr. Max Muster");
  });

  it("keeps names without a salutation or title as they are", () => {
    expect(doctorNameWithTitle("Dr.", "Max Muster")).toBe("Dr. Max Muster");
    expect(doctorNameWithTitle(null, "Herr Max Muster")).toBe("Herr Max Muster");
    expect(doctorNameWithTitle("", "")).toBe("");
  });

  it("labels the specialty key shown next to the doctor", () => {
    expect(specializationLabelForValue("endokrinologie_und_diabetologie", [], "ru")).toBe("Эндокринология и диабетология");
  });
});
