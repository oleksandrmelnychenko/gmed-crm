import { useState, type FormEvent } from "react";
import { UserRoundPlus } from "lucide-react";

import {
  AdminSheetScaffold,
  SheetFormFooter,
} from "@/components/admin-page-patterns";
import { Banner, Field, checkboxClass } from "@/components/ui-shell";
import { NativeComboboxSelect } from "@/components/ui/combobox-select";
import { Input } from "@/components/ui/input";
import { Sheet, SheetContent } from "@/components/ui/sheet";
import { isValidEmailAddress } from "@/lib/contact-validation";
import { useLang } from "@/lib/i18n";
import {
  canCreateInterpreterUserAccount,
  normalizeInterpreterAccountDraft,
} from "@/pages/interpreters.model";

import {
  createInterpreterUserAccount,
  createStandaloneInterpreter,
} from "../../data/interpreters-api";
import type { StaffPageCopy } from "../../model/copy";
import { emptyCreateInterpreterAccountForm } from "../../model/profile-mapper";
import type {
  CreateInterpreterAccountForm,
  InterpreterRecord,
} from "../../model/types";
import {
  interpreterInputClass,
  interpreterSelectClass,
} from "../shared/interpreter-ui-primitives";

export type CreateInterpreterSheetProps = {
  canCreateUserAccounts: boolean;
  copy: StaffPageCopy;
  onClose: () => void;
  onCreated: (created: InterpreterRecord, noticeMessage: string) => void;
};

export function CreateInterpreterSheet({
  canCreateUserAccounts,
  copy,
  onClose,
  onCreated,
}: CreateInterpreterSheetProps) {
  const { t } = useLang();
  const [createAccountSaving, setCreateAccountSaving] = useState(false);
  const [createAccountError, setCreateAccountError] = useState("");
  const [createAccountForm, setCreateAccountForm] =
    useState<CreateInterpreterAccountForm>(() =>
      canCreateUserAccounts
        ? emptyCreateInterpreterAccountForm()
        : {
            ...emptyCreateInterpreterAccountForm(),
            employmentKind: "external",
            createUserAccount: false,
          },
    );

  const createUserAccountAllowed =
    canCreateUserAccounts && canCreateInterpreterUserAccount(createAccountForm);

  function patchCreateAccountForm(patch: Partial<CreateInterpreterAccountForm>) {
    setCreateAccountForm((current) => {
      const normalized = normalizeInterpreterAccountDraft({ ...current, ...patch });
      return canCreateUserAccounts
        ? normalized
        : { ...normalized, createUserAccount: false };
    });
  }

  async function handleCreateInterpreterAccount(
    event: FormEvent<HTMLFormElement>,
  ) {
    event.preventDefault();
    const accountDraft = normalizeInterpreterAccountDraft(createAccountForm);
    const shouldCreateUserAccount =
      canCreateUserAccounts &&
      accountDraft.createUserAccount &&
      canCreateInterpreterUserAccount(accountDraft);
    if (!accountDraft.name.trim()) {
      setCreateAccountError(copy.nameRequired);
      return;
    }
    if (shouldCreateUserAccount && !accountDraft.email.trim()) {
      setCreateAccountError(copy.nameEmailRequired);
      return;
    }
    if (accountDraft.email.trim() && !isValidEmailAddress(accountDraft.email)) {
      setCreateAccountError(copy.emailInvalid);
      return;
    }
    if (shouldCreateUserAccount && accountDraft.password.length < 8) {
      setCreateAccountError(copy.passwordLengthError);
      return;
    }

    setCreateAccountSaving(true);
    setCreateAccountError("");
    try {
      const profile = {
        status: accountDraft.status,
        contractType: accountDraft.contractType || "employee",
        employmentKind: accountDraft.employmentKind,
        access: {
          level: "appointment_only",
          autoBlockPolicy: "immediate",
        },
      };

      if (!shouldCreateUserAccount) {
        const created = await createStandaloneInterpreter({
          name: accountDraft.name.trim(),
          email: accountDraft.email.trim() || null,
          profile,
        });
        onCreated(created, copy.staffProfileCreated);
        return;
      }

      const createdRecord = await createInterpreterUserAccount({
        name: accountDraft.name.trim(),
        email: accountDraft.email.trim(),
        password: accountDraft.password,
        role: accountDraft.role,
        profile,
      });
      onCreated(createdRecord, copy.accountCreated);
    } catch (createError) {
      setCreateAccountError(
        createError instanceof Error
          ? createError.message
          : shouldCreateUserAccount
            ? copy.createAccountFailed
            : copy.createStaffProfileFailed,
      );
    } finally {
      setCreateAccountSaving(false);
    }
  }

  return (
    <Sheet
      open
      onOpenChange={(open) => {
        if (!open) onClose();
      }}
    >
      <SheetContent
        side="right"
        className="w-full max-h-[var(--vvh,100dvh)] border-l border-border p-0 data-[side=right]:sm:max-w-[min(94vw,720px)] data-[side=right]:lg:max-w-[720px]"
      >
        <form
          onSubmit={handleCreateInterpreterAccount}
          className="flex min-h-0 flex-1 flex-col"
        >
          <AdminSheetScaffold
            icon={UserRoundPlus}
            title={
              canCreateUserAccounts
                ? copy.createAccountTitle
                : copy.createExternalProfileTitle
            }
            description={
              canCreateUserAccounts
                ? copy.createAccountDescription
                : copy.createExternalProfileDescription
            }
            footer={
              <SheetFormFooter
                cancelLabel={t.common_cancel}
                submitLabel={
                  canCreateUserAccounts && createAccountForm.createUserAccount
                    ? copy.createAccount
                    : copy.createStaffProfile
                }
                submittingLabel={copy.creating}
                submitting={createAccountSaving}
                onCancel={onClose}
              />
            }
          >
            <div className="space-y-4">
              {createAccountError ? (
                <Banner tone="error" withIcon>
                  {createAccountError}
                </Banner>
              ) : null}
              <div className="grid grid-cols-1 gap-3 sm:grid-cols-2 lg:grid-cols-3">
                <Field label={copy.name}>
                  <Input
                    className={interpreterInputClass}
                    value={createAccountForm.name}
                    onChange={(event) =>
                      patchCreateAccountForm({ name: event.target.value })
                    }
                    required
                  />
                </Field>
                <Field label={copy.email}>
                  <Input
                    type="email"
                    className={interpreterInputClass}
                    value={createAccountForm.email}
                    onChange={(event) =>
                      patchCreateAccountForm({ email: event.target.value })
                    }
                    required={
                      canCreateUserAccounts && createAccountForm.createUserAccount
                    }
                  />
                </Field>
                {canCreateUserAccounts ? (
                  <>
                    <Field label={copy.temporaryPassword}>
                      <Input
                        type="password"
                        className={interpreterInputClass}
                        value={createAccountForm.password}
                        disabled={!createAccountForm.createUserAccount}
                        onChange={(event) =>
                          patchCreateAccountForm({ password: event.target.value })
                        }
                        required={createAccountForm.createUserAccount}
                      />
                    </Field>
                    <Field label={copy.role}>
                      <NativeComboboxSelect
                        className={interpreterSelectClass}
                        value={createAccountForm.role}
                        disabled={!createAccountForm.createUserAccount}
                        onChange={(event) =>
                          patchCreateAccountForm({
                            role: event.target
                              .value as CreateInterpreterAccountForm["role"],
                          })
                        }
                      >
                        <option value="interpreter">
                          {copy.roles.interpreter}
                        </option>
                        <option value="teamlead_interpreter">
                          {copy.roles.teamlead_interpreter}
                        </option>
                      </NativeComboboxSelect>
                    </Field>
                  </>
                ) : null}
                <Field label={copy.contractType}>
                  <NativeComboboxSelect
                    className={interpreterSelectClass}
                    value={createAccountForm.contractType}
                    onChange={(event) =>
                      patchCreateAccountForm({ contractType: event.target.value })
                    }
                  >
                    <option value="employee">{copy.contractTypes.employee}</option>
                    <option value="freelancer">
                      {copy.contractTypes.freelancer}
                    </option>
                    <option value="hourly">{copy.contractTypes.hourly}</option>
                  </NativeComboboxSelect>
                </Field>
                <Field label={copy.employmentKind}>
                  <NativeComboboxSelect
                    className={interpreterSelectClass}
                    value={createAccountForm.employmentKind}
                    onChange={(event) =>
                      patchCreateAccountForm({
                        employmentKind: event.target.value,
                      })
                    }
                  >
                    <option value="internal">
                      {copy.employmentKinds.internal}
                    </option>
                    <option value="external">
                      {copy.employmentKinds.external}
                    </option>
                  </NativeComboboxSelect>
                </Field>
              </div>
              <div className="flex flex-wrap items-center justify-between gap-3 rounded-lg border border-border/60 bg-muted/20 px-3 py-2.5">
                <label className="flex items-center gap-2 text-sm text-foreground">
                  <input
                    type="checkbox"
                    className={checkboxClass}
                    checked={
                      canCreateUserAccounts && createAccountForm.createUserAccount
                    }
                    disabled={!createUserAccountAllowed}
                    onChange={(event) =>
                      patchCreateAccountForm({
                        createUserAccount: event.target.checked,
                      })
                    }
                  />
                  {copy.createAccountInUsers}
                </label>
                {!canCreateUserAccounts ? (
                  <p className="text-xs text-muted-foreground">
                    {copy.userAccountPermissionRequired}
                  </p>
                ) : !createUserAccountAllowed ? (
                  <p className="text-xs text-amber-700">
                    {copy.externalAccountBlocked}
                  </p>
                ) : null}
              </div>
            </div>
          </AdminSheetScaffold>
        </form>
      </SheetContent>
    </Sheet>
  );
}

export default CreateInterpreterSheet;
