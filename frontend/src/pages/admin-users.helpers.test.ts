import { describe, expect, it } from "vitest";

import {
  ADMIN_USER_ROLE_KEYS,
  canManageAdminAccount,
  canSaveAdminUserEdit,
  describeAdminUserError,
  getAdminUserActions,
  getAssignableAdminUserRoles,
  getOptionalAdminPasswordError,
  getRequiredAdminPasswordError,
  generateAdminPassword,
  isAdminUserLoginPaused,
  isPasswordConfirmationMismatch,
  type AdminUserActionTarget,
} from "./admin-users.helpers";

const messages = {
  login_error_password_short: "Minimum 8 characters",
  login_error_password_long: "Password too long",
  users_password_policy_complexity:
    "Password must contain uppercase and lowercase letters, a number, and a symbol",
};

describe("admin user password validation", () => {
  it("requires user passwords to be at least eight characters", () => {
    expect(getRequiredAdminPasswordError("1", messages)).toBe(
      "Minimum 8 characters",
    );
    expect(getRequiredAdminPasswordError("Password1!", messages)).toBeNull();
  });

  it("requires uppercase, lowercase, digit, and symbol classes", () => {
    expect(getRequiredAdminPasswordError("12345678", messages)).toBe(
      messages.users_password_policy_complexity,
    );
    expect(getRequiredAdminPasswordError("password1!", messages)).toBe(
      messages.users_password_policy_complexity,
    );
    expect(getRequiredAdminPasswordError("PASSWORD1!", messages)).toBe(
      messages.users_password_policy_complexity,
    );
    expect(getRequiredAdminPasswordError("Password!", messages)).toBe(
      messages.users_password_policy_complexity,
    );
    expect(getRequiredAdminPasswordError("Password1", messages)).toBe(
      messages.users_password_policy_complexity,
    );
  });

  it("allows empty optional reset passwords but validates entered values", () => {
    expect(getOptionalAdminPasswordError("", messages)).toBeNull();
    expect(getOptionalAdminPasswordError("1", messages)).toBe(
      "Minimum 8 characters",
    );
  });

  it("detects confirmation mismatches only after confirmation input starts", () => {
    expect(isPasswordConfirmationMismatch("Password1!", "")).toBe(false);
    expect(isPasswordConfirmationMismatch("Password1!", "Password1?")).toBe(
      true,
    );
    expect(isPasswordConfirmationMismatch("Password1!", "Password1!")).toBe(
      false,
    );
  });

  it("generates a strong password that already matches the account policy", () => {
    const password = generateAdminPassword();

    expect(password).toHaveLength(16);
    expect(getRequiredAdminPasswordError(password, messages)).toBeNull();
  });

  it("enables edit save for a valid password-only change", () => {
    expect(
      canSaveAdminUserEdit({
        profileDirty: false,
        password: "Password1!",
        confirmation: "Password1!",
        passwordError: null,
        saving: false,
      }),
    ).toBe(true);
  });

  it("blocks edit save when a password draft is incomplete or invalid", () => {
    expect(
      canSaveAdminUserEdit({
        profileDirty: true,
        password: "Password1!",
        confirmation: "",
        passwordError: null,
        saving: false,
      }),
    ).toBe(false);
    expect(
      canSaveAdminUserEdit({
        profileDirty: false,
        password: "password",
        confirmation: "password",
        passwordError: messages.users_password_policy_complexity,
        saving: false,
      }),
    ).toBe(false);
  });
});

const guardMessages = {
  users_last_ceo_protected: "Last CEO is protected",
  users_ceo_managed_by_ceo_only: "Only the CEO manages CEO accounts",
  users_cannot_deactivate_self: "You cannot deactivate yourself",
};

function user(overrides: Partial<AdminUserActionTarget> = {}): AdminUserActionTarget {
  return {
    id: "u-1",
    role: "billing",
    is_active: true,
    locked_until: null,
    active_sessions: 0,
    totp_enrolled: false,
    ...overrides,
  };
}

describe("admin users page model", () => {
  it("offers the ceo role only to holders of users.manage_ceo, the assistant role to the IT admin too (QA E-4)", () => {
    expect(getAssignableAdminUserRoles(true)).toEqual(
      ADMIN_USER_ROLE_KEYS.filter((role) => role !== "patient"),
    );
    const itAdminRoles = getAssignableAdminUserRoles(false);
    expect(itAdminRoles).not.toContain("ceo");
    // Owner decision 2026-09-20: the IT admin manages every user but the CEO.
    expect(itAdminRoles).toContain("ceo_assistant");
    expect(itAdminRoles).toEqual(
      ADMIN_USER_ROLE_KEYS.filter((role) => role !== "ceo" && role !== "patient"),
    );
  });

  it("never offers the patient role and keeps a portal account on its role", () => {
    expect(getAssignableAdminUserRoles(true)).not.toContain("patient");
    expect(getAssignableAdminUserRoles(false, "billing")).not.toContain("patient");
    // QA E-30: a portal login never becomes a staff login.
    expect(getAssignableAdminUserRoles(true, "patient")).toEqual(["patient"]);
    expect(getAssignableAdminUserRoles(false, "patient")).toEqual(["patient"]);
  });

  it("leaves portal accounts of patients and leads to the CEO (QA E-05)", () => {
    const portalRow = user({ role: "patient", locked_until: "2999-01-01T00:00:00Z", active_sessions: 1, totp_enrolled: true });
    expect(getAdminUserActions(portalRow, { canManageCeo: false, currentUserId: "it-admin" })).toMatchObject({
      canManage: false,
      canEdit: false,
      canUnlock: false,
      canRevokeSessions: false,
      canResetTotp: false,
      canDeactivate: false,
    });
    expect(
      getAdminUserActions(portalRow, { canManageCeo: true, canManagePortalAccounts: true, currentUserId: "ceo" }),
    ).toMatchObject({ canManage: true, canEdit: true, canUnlock: true });
    expect(canManageAdminAccount("patient", false)).toBe(false);
    expect(canManageAdminAccount("patient", true, true)).toBe(true);
    expect(
      describeAdminUserError({ code: "portal_account_managed_elsewhere", status: 403 }, {
        ...guardMessages,
        users_portal_account_managed_elsewhere: "Managed in the record",
        users_portal_role_change_forbidden: "No portal to staff",
      }),
    ).toBe("Managed in the record");
    expect(
      describeAdminUserError({ code: "portal_role_change_forbidden", status: 422 }, {
        ...guardMessages,
        users_portal_account_managed_elsewhere: "Managed in the record",
        users_portal_role_change_forbidden: "No portal to staff",
      }),
    ).toBe("No portal to staff");
  });

  it("keeps the CEO row read-only for the technical admin, not the CEO Assistant's (QA E-4)", () => {
    const assistantRow = user({ role: "ceo_assistant", locked_until: "2999-01-01T00:00:00Z", active_sessions: 2, totp_enrolled: true });
    expect(getAdminUserActions(assistantRow, { canManageCeo: false, currentUserId: "it-admin" })).toMatchObject({
      canManage: true,
      canEdit: true,
      canUnlock: true,
      canRevokeSessions: true,
      canResetTotp: true,
      canDeactivate: true,
    });
    for (const role of ["ceo"] as const) {
      const protectedRow = user({ role, locked_until: "2999-01-01T00:00:00Z", active_sessions: 2, totp_enrolled: true });
      const forItAdmin = getAdminUserActions(protectedRow, { canManageCeo: false, currentUserId: "it-admin" });
      expect(forItAdmin, role).toMatchObject({
        canManage: false,
        canEdit: false,
        canUnlock: false,
        canRevokeSessions: false,
        canResetTotp: false,
        canDeactivate: false,
        canActivate: false,
        isLocked: true,
      });
      const forCeo = getAdminUserActions(protectedRow, { canManageCeo: true, currentUserId: "other-ceo" });
      expect(forCeo, role).toMatchObject({
        canManage: true,
        canEdit: true,
        canUnlock: true,
        canRevokeSessions: true,
        canResetTotp: true,
        canDeactivate: true,
        canActivate: false,
      });
    }
  });

  it("leaves the CEO's sessions and pending logins to the CEO on the settings page", () => {
    expect(canManageAdminAccount("ceo", false)).toBe(false);
    expect(canManageAdminAccount("ceo", true)).toBe(true);
    expect(canManageAdminAccount("ceo_assistant", false)).toBe(true);
    expect(canManageAdminAccount("ceo_assistant", true)).toBe(true);
    for (const role of ADMIN_USER_ROLE_KEYS.filter((key) => key !== "ceo" && key !== "patient")) {
      expect(canManageAdminAccount(role, false), role).toBe(true);
    }
  });

  it("offers unlock, revoke and TOTP reset only when there is something to act on", () => {
    const plain = getAdminUserActions(user(), { canManageCeo: false, currentUserId: "it-admin" });
    expect(plain).toMatchObject({
      canEdit: true,
      canUnlock: false,
      canRevokeSessions: false,
      canResetTotp: false,
      canDeactivate: true,
      canActivate: false,
    });
    const busy = getAdminUserActions(
      user({ locked_until: "2999-01-01T00:00:00Z", active_sessions: 3, totp_enrolled: true }),
      { canManageCeo: false, currentUserId: "it-admin" },
    );
    expect(busy).toMatchObject({ canUnlock: true, canRevokeSessions: true, canResetTotp: true });
    const expiredLock = getAdminUserActions(
      user({ locked_until: "2000-01-01T00:00:00Z" }),
      { canManageCeo: false, currentUserId: "it-admin" },
    );
    expect(expiredLock.isLocked).toBe(false);
    expect(expiredLock.canUnlock).toBe(false);
  });

  it("offers the unlock for a sign-in pause at one address although the account is not locked", () => {
    const now = Date.parse("2026-11-10T15:00:00Z");
    const paused = user({ login_paused_until: "2026-11-10T15:30:00Z" });
    expect(isAdminUserLoginPaused(paused, now)).toBe(true);
    expect(isAdminUserLoginPaused(user({ login_paused_until: "2026-11-10T14:59:00Z" }), now)).toBe(false);
    expect(isAdminUserLoginPaused(user({ login_paused_until: null }), now)).toBe(false);
    expect(isAdminUserLoginPaused(user(), now)).toBe(false);

    const actions = getAdminUserActions(paused, { canManageCeo: false, currentUserId: "it-admin", now });
    expect(actions).toMatchObject({ isLocked: false, isLoginPaused: true, canUnlock: true });
    // A paused CEO stays with the CEO.
    const ceoPaused = getAdminUserActions(
      user({ role: "ceo", login_paused_until: "2026-11-10T15:30:00Z" }),
      { canManageCeo: false, currentUserId: "it-admin", now },
    );
    expect(ceoPaused).toMatchObject({ isLoginPaused: true, canUnlock: false });
    const over = getAdminUserActions(
      user({ login_paused_until: "2026-11-10T14:00:00Z" }),
      { canManageCeo: false, currentUserId: "it-admin", now },
    );
    expect(over).toMatchObject({ isLoginPaused: false, canUnlock: false });
  });

  it("never offers self-deactivation or self-unlock and offers activation for inactive rows", () => {
    const self = getAdminUserActions(
      user({ id: "me", locked_until: "2999-01-01T00:00:00Z", login_paused_until: "2999-01-01T00:00:00Z" }),
      { canManageCeo: true, currentUserId: "me" },
    );
    expect(self.canDeactivate).toBe(false);
    expect(self.canUnlock).toBe(false);
    const inactive = getAdminUserActions(user({ is_active: false }), { canManageCeo: false, currentUserId: "me" });
    expect(inactive.canDeactivate).toBe(false);
    expect(inactive.canActivate).toBe(true);
  });

  it("maps the server guards to readable text and keeps other messages", () => {
    expect(
      describeAdminUserError({ code: "last_ceo_protected", status: 409, message: "The last active CEO account cannot be deactivated or demoted" }, guardMessages),
    ).toBe("Last CEO is protected");
    expect(
      describeAdminUserError({ status: 403, message: "Forbidden" }, guardMessages, "ceo"),
    ).toBe("Only the CEO manages CEO accounts");
    expect(
      describeAdminUserError({ status: 403, message: "Forbidden" }, guardMessages, "ceo_assistant"),
    ).toBe("Forbidden");
    expect(
      describeAdminUserError({ status: 403, message: "Forbidden" }, guardMessages, "billing"),
    ).toBe("Forbidden");
    expect(
      describeAdminUserError(new Error("Cannot deactivate yourself"), guardMessages),
    ).toBe("You cannot deactivate yourself");
    expect(describeAdminUserError(new Error("Invalid role"), guardMessages)).toBe("Invalid role");
    expect(describeAdminUserError("boom", guardMessages)).toBe("boom");
  });

  it("names a taken e-mail address in the viewer's language", () => {
    const withEmailText = { ...guardMessages, users_email_already_exists: "Адрес уже занят" };
    expect(
      describeAdminUserError(
        { code: "email_already_exists", status: 409, message: "Email already exists" },
        withEmailText,
      ),
    ).toBe("Адрес уже занят");
    // An older server sends only the English sentence.
    expect(describeAdminUserError(new Error("Email already exists"), withEmailText)).toBe("Адрес уже занят");
    expect(describeAdminUserError(new Error("Email already exists"), guardMessages)).toBe(
      "Email already exists",
    );
  });

  it("words the server's refusal of a user without a role (QA 2026-11-12 D-6)", () => {
    const withRoleText = { ...guardMessages, users_role_required: "Выберите роль" };
    expect(
      describeAdminUserError(
        { code: "role_required", status: 422, message: "Choose a role for the new user" },
        withRoleText,
      ),
    ).toBe("Выберите роль");
    expect(
      describeAdminUserError({ code: "role_required", status: 422, message: "Choose a role for the new user" }, guardMessages),
    ).toBe("Choose a role for the new user");
  });
});
