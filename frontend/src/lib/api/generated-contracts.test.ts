import { describe, expect, it } from "vitest";

import {
  GENERATED_CAPABILITIES,
  GENERATED_ROLES,
  type GeneratedCapability,
  type GeneratedRole,
  type LeadsCreateLeadRequest,
} from "./generated-contracts";
import type { CreateLeadBody } from "./types";
import { ALL_CAPABILITIES, ROLE_CAPABILITIES } from "../permissions";

describe("Rust-generated API contracts", () => {
  it("matches every frontend capability with Rust Capability registry", () => {
    expect([...ALL_CAPABILITIES]).toEqual([...GENERATED_CAPABILITIES]);
  });

  it("covers every Rust Role in frontend ROLE_CAPABILITIES", () => {
    const frontendRoles = Object.keys(ROLE_CAPABILITIES).sort();
    const rustRoles = [...GENERATED_ROLES].sort();
    expect(frontendRoles).toEqual(rustRoles);
  });

  it("keeps key request payloads structurally compatible with Rust DTOs", () => {
    const sampleRole: GeneratedRole = "patient_manager";
    const sampleCap: GeneratedCapability = "orders.edit";
    const body: CreateLeadBody = {
      first_name: "Anna",
      last_name: "Muster",
      email: "anna@example.test",
    };
    const asRustDto: LeadsCreateLeadRequest = {
      first_name: body.first_name,
      last_name: body.last_name,
      email: body.email,
    };
    expect(sampleRole).toBe("patient_manager");
    expect(sampleCap).toBe("orders.edit");
    expect(asRustDto.first_name).toBe("Anna");
  });
});
