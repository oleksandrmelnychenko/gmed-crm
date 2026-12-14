import { useCallback, useEffect, useState, type FormEvent } from "react";
import {
  BadgeCheck,
  ContactRound,
  GraduationCap,
  Languages,
  Phone,
  Plus,
  Scale,
  Settings2,
  Trash2,
  Wallet,
} from "lucide-react";

import {
  AdminSheetScaffold,
  SheetActionsFooter,
  SheetFormFooter,
} from "@/components/admin-page-patterns";
import { ReadOnlyScope } from "@/components/read-only-scope";
import {
  Banner,
  Field,
  Section,
  checkboxClass,
  textareaClass,
} from "@/components/ui-shell";
import { Button } from "@/components/ui/button";
import {
  CitizenshipMultiSelect,
  citizenshipFieldLabel,
} from "@/components/ui/citizenship-multi-select";
import { NativeComboboxSelect } from "@/components/ui/combobox-select";
import { FilePicker } from "@/components/ui/file-picker";
import { Input } from "@/components/ui/input";
import { MoneyInput } from "@/components/ui/money-input";
import { SectionHeading } from "@/components/ui/section-heading";
import { Sheet, SheetContent } from "@/components/ui/sheet";
import { useLang } from "@/lib/i18n";
import { cn } from "@/lib/utils";
import {
  emptyInterpreterLanguage,
  interpreterLanguageRecordToForm,
  type InterpreterLanguageForm,
} from "@/pages/interpreters.model";

import {
  downloadInterpreterProfileDocument,
  fetchInterpreterLanguages,
  fetchInterpreterOperations,
  saveInterpreterLanguages,
  saveInterpreterProfile,
  uploadInterpreterProfileDocument,
} from "../../data/interpreters-api";
import {
  translateInterpreterSaveError,
  translatedLoadError,
  type StaffPageCopy,
} from "../../model/copy";
import {
  emptyCredential,
  formToProfile,
  profileToForm,
  staffRoleLabel,
} from "../../model/profile-mapper";
import type {
  CredentialForm,
  InterpreterOperations,
  InterpreterProfile,
  InterpreterProfileForm,
  InterpreterRecord,
  UploadedProfileDocument,
} from "../../model/types";
import { InterpreterWorkloadSection } from "../sections/interpreter-workload-section";
import {
  interpreterInputClass,
  interpreterSelectClass,
} from "../shared/interpreter-ui-primitives";

export type InterpreterProfileSheetProps = {
  selected: InterpreterRecord;
  canEditProfiles: boolean;
  canManageFinance: boolean;
  isEditingOwnProfile: boolean;
  copy: StaffPageCopy;
  onClose: () => void;
  onProfileUpdated: (interpreterId: string, profile: InterpreterProfile) => void;
};

export function InterpreterProfileSheet({
  selected,
  canEditProfiles,
  canManageFinance,
  isEditingOwnProfile,
  copy,
  onClose,
  onProfileUpdated,
}: InterpreterProfileSheetProps) {
  const { lang, t } = useLang();
  const profileCopy = copy.profile;
  const financeFieldsDisabled =
    !canEditProfiles || !canManageFinance || isEditingOwnProfile;

  const [form, setForm] = useState<InterpreterProfileForm>(() =>
    profileToForm(selected.profile),
  );
  const [saving, setSaving] = useState(false);
  const [sheetError, setSheetError] = useState("");
  const [sheetNotice, setSheetNotice] = useState("");
  const [operations, setOperations] = useState<InterpreterOperations | null>(null);
  const [operationsLoading, setOperationsLoading] = useState(false);
  const [languages, setLanguages] = useState<InterpreterLanguageForm[]>([]);
  const [languagesLoading, setLanguagesLoading] = useState(false);
  const [uploadingDocumentKey, setUploadingDocumentKey] = useState("");

  const loadOperations = useCallback(
    async (id: string) => {
      setOperationsLoading(true);
      try {
        const data = await fetchInterpreterOperations(id);
        setOperations(data);
      } catch (loadError) {
        setSheetError(translatedLoadError(loadError, copy.loadFailed));
      } finally {
        setOperationsLoading(false);
      }
    },
    [copy.loadFailed],
  );

  const loadLanguages = useCallback(
    async (id: string) => {
      setLanguagesLoading(true);
      try {
        const data = await fetchInterpreterLanguages(id);
        setLanguages(
          data
            .filter((item) => item.is_active)
            .map(interpreterLanguageRecordToForm),
        );
      } catch (loadError) {
        setSheetError(translatedLoadError(loadError, copy.loadFailed));
        setLanguages([]);
      } finally {
        setLanguagesLoading(false);
      }
    },
    [copy.loadFailed],
  );

  useEffect(() => {
    void loadOperations(selected.id);
    void loadLanguages(selected.id);
  }, [loadLanguages, loadOperations, selected.id]);

  function patchForm(patch: Partial<InterpreterProfileForm>) {
    setForm((current) => ({ ...current, ...patch }));
  }

  function patchCredential(index: number, patch: Partial<CredentialForm>) {
    setForm((current) => ({
      ...current,
      credentials: current.credentials.map((credential, itemIndex) =>
        itemIndex === index ? { ...credential, ...patch } : credential,
      ),
    }));
  }

  function addCredential() {
    setForm((current) => ({
      ...current,
      credentials: [...current.credentials, emptyCredential()],
    }));
  }

  function removeCredential(index: number) {
    setForm((current) => ({
      ...current,
      credentials: current.credentials.filter((_, itemIndex) => itemIndex !== index),
    }));
  }

  function patchLanguage(index: number, patch: Partial<InterpreterLanguageForm>) {
    setLanguages((current) =>
      current.map((language, itemIndex) =>
        itemIndex === index ? { ...language, ...patch } : language,
      ),
    );
  }

  function addLanguage() {
    setLanguages((current) => [...current, emptyInterpreterLanguage()]);
  }

  function removeLanguage(index: number) {
    setLanguages((current) =>
      current.filter((_, itemIndex) => itemIndex !== index),
    );
  }

  async function uploadProfileDocument(
    documentKind: string,
    file: File | null | undefined,
    onUploaded: (document: UploadedProfileDocument) => void,
    uploadKey: string,
  ) {
    if (!file || !canEditProfiles) return;
    setUploadingDocumentKey(uploadKey);
    setSheetError("");
    setSheetNotice("");
    try {
      const document = await uploadInterpreterProfileDocument(
        selected.id,
        documentKind,
        file,
      );
      onUploaded(document);
      setSheetNotice(copy.uploadSavedNotice);
    } catch (uploadError) {
      setSheetError(
        uploadError instanceof Error ? uploadError.message : copy.uploadFailed,
      );
    } finally {
      setUploadingDocumentKey("");
    }
  }

  async function downloadProfileDocument(documentId: string, fallbackName: string) {
    if (!documentId) return;
    setSheetError("");
    try {
      await downloadInterpreterProfileDocument(selected.id, documentId, fallbackName);
    } catch (downloadError) {
      setSheetError(
        downloadError instanceof Error
          ? downloadError.message
          : copy.downloadFailed,
      );
    }
  }

  async function handleSubmit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    if (!canEditProfiles) return;
    setSaving(true);
    setSheetError("");
    setSheetNotice("");
    try {
      const result = await saveInterpreterProfile(
        selected.id,
        formToProfile(form),
      );
      await saveInterpreterLanguages(selected.id, languages);
      onProfileUpdated(selected.id, result.profile);
      setForm(profileToForm(result.profile));
      await Promise.all([loadLanguages(selected.id), loadOperations(selected.id)]);
      setSheetNotice(copy.profileSaved);
    } catch (saveError) {
      setSheetError(translateInterpreterSaveError(saveError, copy));
    } finally {
      setSaving(false);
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
        className="w-full max-h-[var(--vvh,100dvh)] border-l border-border p-0 data-[side=right]:sm:max-w-[min(94vw,920px)] data-[side=right]:md:max-w-[min(92vw,920px)] data-[side=right]:lg:max-w-[min(90vw,920px)]"
      >
        <form onSubmit={handleSubmit} className="flex min-h-0 flex-1 flex-col">
          <AdminSheetScaffold
            icon={Languages}
            title={selected.name}
            description={`${selected.email || copy.notSet} · ${staffRoleLabel(selected.role, copy, t)}`}
            footer={
              canEditProfiles ? (
                <SheetFormFooter
                  cancelLabel={t.common_cancel}
                  submitLabel={copy.save}
                  submittingLabel={copy.saving}
                  submitting={saving}
                  onCancel={onClose}
                />
              ) : (
                <SheetActionsFooter>
                  <Button
                    type="button"
                    variant="outline"
                    className="min-h-10 rounded-lg pointer-coarse:min-h-11 lg:pointer-fine:h-8 lg:pointer-fine:min-h-0"
                    onClick={onClose}
                  >
                    {t.common_close}
                  </Button>
                </SheetActionsFooter>
              )
            }
          >
            <ReadOnlyScope active={!canEditProfiles}>
              {sheetError ? (
                <Banner tone="error" withIcon>
                  {sheetError}
                </Banner>
              ) : null}
              {sheetNotice ? (
                <div className="rounded-lg border border-emerald-300 bg-emerald-50 px-4 py-3 text-sm text-emerald-700">
                  {sheetNotice}
                </div>
              ) : null}
              <div className="space-y-6">
                <Section icon={ContactRound} title={copy.coreData}>
                  <div className="grid grid-cols-1 gap-3 sm:grid-cols-2 lg:grid-cols-3">
                    <Field label={copy.status}>
                      <NativeComboboxSelect
                        className={interpreterSelectClass}
                        value={form.status}
                        onChange={(event) => patchForm({ status: event.target.value })}
                      >
                        <option value="active">{copy.statuses.active}</option>
                        <option value="vacation">{copy.statuses.vacation}</option>
                        <option value="sick">{copy.statuses.sick}</option>
                        <option value="training">{copy.statuses.training}</option>
                        <option value="blocked">{copy.statuses.blocked}</option>
                        <option value="terminated">{copy.statuses.terminated}</option>
                      </NativeComboboxSelect>
                    </Field>
                    <Field label={copy.contractType}>
                      <NativeComboboxSelect
                        className={interpreterSelectClass}
                        value={form.contractType}
                        onChange={(event) =>
                          patchForm({ contractType: event.target.value })
                        }
                      >
                        <option value="">{copy.notSet}</option>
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
                        value={form.employmentKind}
                        onChange={(event) =>
                          patchForm({ employmentKind: event.target.value })
                        }
                      >
                        <option value="">{copy.notSet}</option>
                        <option value="internal">
                          {copy.employmentKinds.internal}
                        </option>
                        <option value="external">
                          {copy.employmentKinds.external}
                        </option>
                      </NativeComboboxSelect>
                    </Field>
                    <Field label={copy.userAccount}>
                      <div className="flex min-h-9 flex-col justify-center gap-1 rounded-lg border border-border bg-muted/30 px-3 py-2">
                        <label className="flex items-center gap-2 text-sm text-foreground">
                          <input
                            type="checkbox"
                            className={checkboxClass}
                            checked={selected.profile_source !== "standalone"}
                            readOnly
                            disabled
                          />
                          {selected.profile_source !== "standalone"
                            ? copy.existsInUsers
                            : form.employmentKind === "external"
                              ? copy.externalAccountBlocked
                              : copy.noUserAccount}
                        </label>
                        {form.employmentKind === "external" &&
                        selected.profile_source !== "standalone" ? (
                          <span className="text-xs text-amber-700">
                            {copy.externalAccountBlocked}
                          </span>
                        ) : null}
                      </div>
                    </Field>
                    <Field label={profileCopy.gender}>
                      <Input
                        className={interpreterInputClass}
                        value={form.gender}
                        onChange={(event) => patchForm({ gender: event.target.value })}
                      />
                    </Field>
                    <Field label={profileCopy.birthDate}>
                      <Input
                        type="date"
                        className={interpreterInputClass}
                        value={form.birthDate}
                        onChange={(event) =>
                          patchForm({ birthDate: event.target.value })
                        }
                      />
                    </Field>
                    <Field label={citizenshipFieldLabel(lang)}>
                      <CitizenshipMultiSelect
                        className={interpreterInputClass}
                        value={form.citizenships}
                        lang={lang}
                        disabled={!canEditProfiles}
                        onChange={(citizenships) => patchForm({ citizenships })}
                      />
                    </Field>
                    <Field label={profileCopy.contractDates}>
                      <div className="grid grid-cols-1 gap-2 sm:grid-cols-2">
                        <Input
                          type="date"
                          className={interpreterInputClass}
                          value={form.contractStartDate}
                          onChange={(event) =>
                            patchForm({ contractStartDate: event.target.value })
                          }
                        />
                        <Input
                          type="date"
                          className={interpreterInputClass}
                          value={form.contractEndDate}
                          onChange={(event) =>
                            patchForm({ contractEndDate: event.target.value })
                          }
                        />
                      </div>
                    </Field>
                  </div>
                </Section>

                <Section icon={Phone} title={profileCopy.contactAvailability}>
                  <div className="grid gap-3 md:grid-cols-2">
                    <Field label={profileCopy.phone}>
                      <Input
                        className={interpreterInputClass}
                        value={form.phone}
                        onChange={(event) => patchForm({ phone: event.target.value })}
                      />
                    </Field>
                    <Field label={profileCopy.emailSecurity}>
                      <label className="flex h-9 items-center gap-2 text-sm">
                        <input
                          type="checkbox"
                          className={checkboxClass}
                          checked={form.emailSecure}
                          disabled={!canEditProfiles}
                          onChange={(event) =>
                            patchForm({ emailSecure: event.target.checked })
                          }
                        />
                        {profileCopy.secureEmailVerified}
                      </label>
                    </Field>
                    <Field label={profileCopy.address}>
                      <Input
                        className={interpreterInputClass}
                        value={form.address}
                        onChange={(event) => patchForm({ address: event.target.value })}
                      />
                    </Field>
                    <Field label={profileCopy.emergencyContact}>
                      <Input
                        className={interpreterInputClass}
                        value={form.emergencyContact}
                        onChange={(event) =>
                          patchForm({ emergencyContact: event.target.value })
                        }
                      />
                    </Field>
                    <Field label={profileCopy.workCountries}>
                      <Input
                        className={interpreterInputClass}
                        value={form.workCountries}
                        onChange={(event) =>
                          patchForm({ workCountries: event.target.value })
                        }
                      />
                    </Field>
                    <Field label={profileCopy.workLocations}>
                      <Input
                        className={interpreterInputClass}
                        value={form.workLocations}
                        onChange={(event) =>
                          patchForm({ workLocations: event.target.value })
                        }
                      />
                    </Field>
                  </div>
                </Section>

                <Section
                  icon={GraduationCap}
                  title={profileCopy.qualificationLanguages}
                >
                  <div className="space-y-3">
                    <div className="flex flex-wrap items-center justify-between gap-2">
                      <h4>
                        <SectionHeading icon={Languages}>
                          {profileCopy.structuredLanguages}
                        </SectionHeading>
                      </h4>
                      {canEditProfiles ? (
                        <Button
                          type="button"
                          variant="outline"
                          className="min-h-10 px-3 text-xs pointer-coarse:min-h-11 lg:pointer-fine:h-8 lg:pointer-fine:min-h-0 lg:pointer-fine:px-2"
                          onClick={addLanguage}
                        >
                          <Plus className="size-3.5" />
                          {profileCopy.addLanguage}
                        </Button>
                      ) : null}
                    </div>
                    {languagesLoading ? (
                      <p className="border-t border-border pt-3 text-xs text-muted-foreground">
                        {profileCopy.loadingLanguages}
                      </p>
                    ) : languages.length > 0 ? (
                      languages.map((language, index) => (
                        <div
                          key={language.formKey}
                          className="grid gap-3 border-t border-border pt-3 md:grid-cols-2 xl:grid-cols-[minmax(80px,0.7fr)_minmax(0,1.1fr)_minmax(90px,0.7fr)_minmax(120px,0.9fr)_minmax(0,1.2fr)_auto]"
                        >
                          <Field label={profileCopy.languageCode}>
                            <Input
                              className={interpreterInputClass}
                              value={language.languageCode}
                              placeholder="de, ru, en, uk..."
                              onChange={(event) =>
                                patchLanguage(index, {
                                  languageCode: event.target.value,
                                })
                              }
                            />
                          </Field>
                          <Field label={profileCopy.languageLabel}>
                            <Input
                              className={interpreterInputClass}
                              value={language.languageLabel}
                              onChange={(event) =>
                                patchLanguage(index, {
                                  languageLabel: event.target.value,
                                })
                              }
                            />
                          </Field>
                          <Field label={profileCopy.cefr}>
                            <NativeComboboxSelect
                              className={interpreterSelectClass}
                              value={language.cefrLevel}
                              onChange={(event) =>
                                patchLanguage(index, {
                                  cefrLevel: event.target.value,
                                })
                              }
                            >
                              <option value="">{profileCopy.notSet}</option>
                              <option value="A1">A1</option>
                              <option value="A2">A2</option>
                              <option value="B1">B1</option>
                              <option value="B2">B2</option>
                              <option value="C1">C1</option>
                              <option value="C2">C2</option>
                            </NativeComboboxSelect>
                          </Field>
                          <Field label={profileCopy.proficiency}>
                            <NativeComboboxSelect
                              className={interpreterSelectClass}
                              value={language.proficiency}
                              onChange={(event) =>
                                patchLanguage(index, {
                                  proficiency: event.target.value,
                                })
                              }
                            >
                              <option value="native">{profileCopy.native}</option>
                              <option value="fluent">{profileCopy.fluent}</option>
                              <option value="working">{profileCopy.working}</option>
                              <option value="basic">{profileCopy.basic}</option>
                              <option value="unknown">{profileCopy.unknown}</option>
                            </NativeComboboxSelect>
                          </Field>
                          <Field label={profileCopy.specialization}>
                            <Input
                              className={interpreterInputClass}
                              value={language.specialization}
                              onChange={(event) =>
                                patchLanguage(index, {
                                  specialization: event.target.value,
                                })
                              }
                            />
                          </Field>
                          {canEditProfiles ? (
                            <div className="flex items-end">
                              <Button
                                type="button"
                                variant="ghost"
                                className="min-h-10 px-3 text-xs pointer-coarse:min-h-11 lg:pointer-fine:h-9 lg:pointer-fine:min-h-0 lg:pointer-fine:px-2"
                                onClick={() => removeLanguage(index)}
                              >
                                <Trash2 className="size-3.5" />
                                {profileCopy.remove}
                              </Button>
                            </div>
                          ) : null}
                        </div>
                      ))
                    ) : (
                      <p className="border-t border-border pt-3 text-xs text-muted-foreground">
                        {profileCopy.noLanguages}
                      </p>
                    )}
                  </div>

                  <div className="grid gap-3 md:grid-cols-2">
                    <Field label={profileCopy.certificates}>
                      <textarea
                        className={cn(
                          textareaClass,
                          "disabled:cursor-not-allowed disabled:bg-muted disabled:opacity-50",
                        )}
                        disabled={!canEditProfiles}
                        value={form.certificates}
                        onChange={(event) =>
                          patchForm({ certificates: event.target.value })
                        }
                      />
                    </Field>
                    <Field label={profileCopy.medicalKnowledge}>
                      <Input
                        className={interpreterInputClass}
                        value={form.medicalKnowledge}
                        onChange={(event) =>
                          patchForm({ medicalKnowledge: event.target.value })
                        }
                      />
                    </Field>
                    <Field label={profileCopy.trainingHistory}>
                      <Input
                        className={interpreterInputClass}
                        value={form.trainingHistory}
                        onChange={(event) =>
                          patchForm({ trainingHistory: event.target.value })
                        }
                      />
                    </Field>
                  </div>

                  <div className="space-y-3">
                    <div className="flex flex-wrap items-center justify-between gap-2">
                      <h4>
                        <SectionHeading icon={BadgeCheck}>
                          {profileCopy.structuredCredentials}
                        </SectionHeading>
                      </h4>
                      {canEditProfiles ? (
                        <Button
                          type="button"
                          variant="outline"
                          className="min-h-10 px-3 text-xs pointer-coarse:min-h-11 lg:pointer-fine:h-8 lg:pointer-fine:min-h-0 lg:pointer-fine:px-2"
                          onClick={addCredential}
                        >
                          <Plus className="size-3.5" />
                          {profileCopy.addCredential}
                        </Button>
                      ) : null}
                    </div>
                    {form.credentials.length > 0 ? (
                      form.credentials.map((credential, index) => (
                        <div
                          key={credential.formKey}
                          className="grid grid-cols-1 gap-3 border-t border-border pt-3 sm:grid-cols-2 lg:grid-cols-4"
                        >
                          <Field label={profileCopy.type}>
                            <NativeComboboxSelect
                              className={interpreterSelectClass}
                              value={credential.credentialType}
                              onChange={(event) =>
                                patchCredential(index, {
                                  credentialType: event.target.value,
                                })
                              }
                            >
                              <option value="certificate">
                                {profileCopy.certificate}
                              </option>
                              <option value="sworn_interpreter">
                                {profileCopy.swornInterpreter}
                              </option>
                              <option value="medical_translation">
                                {profileCopy.medicalTranslation}
                              </option>
                              <option value="training">
                                {profileCopy.training}
                              </option>
                            </NativeComboboxSelect>
                          </Field>
                          <Field label={profileCopy.title}>
                            <Input
                              className={interpreterInputClass}
                              value={credential.title}
                              onChange={(event) =>
                                patchCredential(index, {
                                  title: event.target.value,
                                })
                              }
                            />
                          </Field>
                          <Field label={profileCopy.issuer}>
                            <Input
                              className={interpreterInputClass}
                              value={credential.issuer}
                              onChange={(event) =>
                                patchCredential(index, {
                                  issuer: event.target.value,
                                })
                              }
                            />
                          </Field>
                          <Field label={profileCopy.validDates}>
                            <div className="grid grid-cols-1 gap-2 sm:grid-cols-2">
                              <Input
                                type="date"
                                className={interpreterInputClass}
                                value={credential.issuedAt}
                                onChange={(event) =>
                                  patchCredential(index, {
                                    issuedAt: event.target.value,
                                  })
                                }
                              />
                              <Input
                                type="date"
                                className={interpreterInputClass}
                                value={credential.expiresAt}
                                onChange={(event) =>
                                  patchCredential(index, {
                                    expiresAt: event.target.value,
                                  })
                                }
                              />
                            </div>
                          </Field>
                          <Field label={profileCopy.document}>
                            <div className="grid gap-2">
                              {credential.documentId ? (
                                <Button
                                  type="button"
                                  variant="outline"
                                  className="min-h-10 justify-start px-3 text-xs pointer-coarse:min-h-11 lg:pointer-fine:h-9 lg:pointer-fine:min-h-0 lg:pointer-fine:px-2"
                                  onClick={() =>
                                    void downloadProfileDocument(
                                      credential.documentId,
                                      credential.documentName || credential.title,
                                    )
                                  }
                                >
                                  {credential.documentName ||
                                    profileCopy.downloadDocument}
                                </Button>
                              ) : !canEditProfiles ? (
                                <span className="flex h-9 items-center text-xs text-muted-foreground">
                                  {copy.notSet}
                                </span>
                              ) : null}
                              {canEditProfiles ? (
                                <FilePicker
                                  aria-label={profileCopy.document}
                                  showSelection={false}
                                  disabled={
                                    uploadingDocumentKey === `credential-${index}`
                                  }
                                  onChange={(event) => {
                                    const file = event.currentTarget.files?.[0];
                                    event.currentTarget.value = "";
                                    void uploadProfileDocument(
                                      "credential",
                                      file,
                                      (document) =>
                                        patchCredential(index, {
                                          documentId: document.id,
                                          documentName: document.original_filename,
                                        }),
                                      `credential-${index}`,
                                    );
                                  }}
                                />
                              ) : null}
                            </div>
                          </Field>
                          <Field label={profileCopy.notes}>
                            <Input
                              className={interpreterInputClass}
                              value={credential.notes}
                              onChange={(event) =>
                                patchCredential(index, {
                                  notes: event.target.value,
                                })
                              }
                            />
                          </Field>
                          {canEditProfiles ? (
                            <div className="flex items-end">
                              <Button
                                type="button"
                                variant="ghost"
                                className="min-h-10 px-3 text-xs pointer-coarse:min-h-11 lg:pointer-fine:h-9 lg:pointer-fine:min-h-0 lg:pointer-fine:px-2"
                                onClick={() => removeCredential(index)}
                              >
                                <Trash2 className="size-3.5" />
                                {profileCopy.remove}
                              </Button>
                            </div>
                          ) : null}
                        </div>
                      ))
                    ) : (
                      <p className="border-t border-border pt-3 text-xs text-muted-foreground">
                        {profileCopy.noCredentials}
                      </p>
                    )}
                  </div>
                </Section>

                <Section icon={Scale} title={profileCopy.legalCompliance}>
                  <div className="grid grid-cols-1 gap-3 sm:grid-cols-2 lg:grid-cols-3">
                    <Field label={profileCopy.confidentiality}>
                      <NativeComboboxSelect
                        className={interpreterSelectClass}
                        value={form.confidentialityStatus}
                        onChange={(event) =>
                          patchForm({ confidentialityStatus: event.target.value })
                        }
                      >
                        <option value="">{profileCopy.notSet}</option>
                        <option value="signed">{profileCopy.signed}</option>
                        <option value="missing">{profileCopy.missing}</option>
                      </NativeComboboxSelect>
                    </Field>
                    <Field label={profileCopy.signedAt}>
                      <Input
                        type="date"
                        className={interpreterInputClass}
                        value={form.confidentialitySignedAt}
                        onChange={(event) =>
                          patchForm({
                            confidentialitySignedAt: event.target.value,
                          })
                        }
                      />
                    </Field>
                    <Field label={profileCopy.document}>
                      <div className="grid gap-2">
                        {form.confidentialityDocumentId ? (
                          <Button
                            type="button"
                            variant="outline"
                            className="min-h-10 justify-start px-3 text-xs pointer-coarse:min-h-11 lg:pointer-fine:h-9 lg:pointer-fine:min-h-0 lg:pointer-fine:px-2"
                            onClick={() =>
                              void downloadProfileDocument(
                                form.confidentialityDocumentId,
                                form.confidentialityDocumentName ||
                                  "confidentiality-document",
                              )
                            }
                          >
                            {form.confidentialityDocumentName ||
                              profileCopy.downloadDocument}
                          </Button>
                        ) : !canEditProfiles ? (
                          <span className="flex h-9 items-center text-xs text-muted-foreground">
                            {copy.notSet}
                          </span>
                        ) : null}
                        {canEditProfiles ? (
                          <FilePicker
                            aria-label={profileCopy.document}
                            showSelection={false}
                            disabled={
                              uploadingDocumentKey === "confidentiality-document"
                            }
                            onChange={(event) => {
                              const file = event.currentTarget.files?.[0];
                              event.currentTarget.value = "";
                              void uploadProfileDocument(
                                "confidentiality",
                                file,
                                (document) =>
                                  patchForm({
                                    confidentialityDocumentId: document.id,
                                    confidentialityDocumentName:
                                      document.original_filename,
                                  }),
                                "confidentiality-document",
                              );
                            }}
                          />
                        ) : null}
                      </div>
                    </Field>
                    <Field label={profileCopy.avvWorkContract}>
                      <NativeComboboxSelect
                        className={interpreterSelectClass}
                        value={form.avvStatus}
                        onChange={(event) =>
                          patchForm({ avvStatus: event.target.value })
                        }
                      >
                        <option value="">{profileCopy.notSet}</option>
                        <option value="signed">{profileCopy.signed}</option>
                        <option value="pending">{profileCopy.pending}</option>
                      </NativeComboboxSelect>
                    </Field>
                    <Field label={profileCopy.avvSignedAt}>
                      <Input
                        type="date"
                        className={interpreterInputClass}
                        value={form.avvSignedAt}
                        onChange={(event) =>
                          patchForm({ avvSignedAt: event.target.value })
                        }
                      />
                    </Field>
                    <Field label={profileCopy.avvDocument}>
                      <div className="grid gap-2">
                        {form.avvDocumentId ? (
                          <Button
                            type="button"
                            variant="outline"
                            className="min-h-10 justify-start px-3 text-xs pointer-coarse:min-h-11 lg:pointer-fine:h-9 lg:pointer-fine:min-h-0 lg:pointer-fine:px-2"
                            onClick={() =>
                              void downloadProfileDocument(
                                form.avvDocumentId,
                                form.avvDocumentName || "avv-document",
                              )
                            }
                          >
                            {form.avvDocumentName || profileCopy.downloadDocument}
                          </Button>
                        ) : !canEditProfiles ? (
                          <span className="flex h-9 items-center text-xs text-muted-foreground">
                            {copy.notSet}
                          </span>
                        ) : null}
                        {canEditProfiles ? (
                          <FilePicker
                            aria-label={profileCopy.avvDocument}
                            showSelection={false}
                            disabled={uploadingDocumentKey === "avv-document"}
                            onChange={(event) => {
                              const file = event.currentTarget.files?.[0];
                              event.currentTarget.value = "";
                              void uploadProfileDocument(
                                "avv",
                                file,
                                (document) =>
                                  patchForm({
                                    avvDocumentId: document.id,
                                    avvDocumentName: document.original_filename,
                                  }),
                                "avv-document",
                              );
                            }}
                          />
                        ) : null}
                      </div>
                    </Field>
                    <Field label={profileCopy.gdprTraining}>
                      <Input
                        type="date"
                        className={interpreterInputClass}
                        value={form.gdprTrainingAt}
                        onChange={(event) =>
                          patchForm({ gdprTrainingAt: event.target.value })
                        }
                      />
                    </Field>
                    <Field label={profileCopy.workPermitValidUntil}>
                      <Input
                        type="date"
                        className={interpreterInputClass}
                        value={form.workPermitValidUntil}
                        onChange={(event) =>
                          patchForm({ workPermitValidUntil: event.target.value })
                        }
                      />
                    </Field>
                  </div>
                </Section>

                <Section icon={Wallet} title={profileCopy.financeAccess}>
                  {canEditProfiles && financeFieldsDisabled ? (
                    <p className="rounded-lg border border-amber-200/80 bg-amber-50/70 px-3 py-2 text-xs text-amber-900">
                      {isEditingOwnProfile
                        ? copy.selfPayEditHint
                        : copy.financeEditForbiddenHint}
                    </p>
                  ) : null}
                  <div className="grid grid-cols-1 gap-3 sm:grid-cols-2 lg:grid-cols-3">
                    <Field label={profileCopy.hourlyRate}>
                      <MoneyInput
                        allowZero
                        disabled={financeFieldsDisabled}
                        className={interpreterInputClass}
                        value={form.hourlyRate}
                        onChange={(event) =>
                          patchForm({ hourlyRate: event.target.value })
                        }
                      />
                    </Field>
                    <Field label={profileCopy.salaryClass}>
                      <Input
                        disabled={financeFieldsDisabled}
                        className={interpreterInputClass}
                        value={form.salaryClass}
                        onChange={(event) =>
                          patchForm({ salaryClass: event.target.value })
                        }
                      />
                    </Field>
                    <Field label={profileCopy.billingStatus}>
                      <NativeComboboxSelect
                        disabled={financeFieldsDisabled}
                        className={interpreterSelectClass}
                        value={form.billingStatus}
                        onChange={(event) =>
                          patchForm({ billingStatus: event.target.value })
                        }
                      >
                        <option value="">{profileCopy.notSet}</option>
                        <option value="unpaid">{profileCopy.unpaid}</option>
                        <option value="paid">{profileCopy.paid}</option>
                        <option value="overdue">{profileCopy.overdue}</option>
                      </NativeComboboxSelect>
                    </Field>
                    <Field label={profileCopy.bankDetails}>
                      <Input
                        disabled={financeFieldsDisabled}
                        className={interpreterInputClass}
                        value={form.bankDetails}
                        onChange={(event) =>
                          patchForm({ bankDetails: event.target.value })
                        }
                      />
                    </Field>
                    <Field label={profileCopy.taxNumber}>
                      <Input
                        disabled={financeFieldsDisabled}
                        className={interpreterInputClass}
                        value={form.taxNumber}
                        onChange={(event) =>
                          patchForm({ taxNumber: event.target.value })
                        }
                      />
                    </Field>
                    <Field label={profileCopy.ustIdnr}>
                      <Input
                        disabled={financeFieldsDisabled}
                        className={interpreterInputClass}
                        value={form.ustIdnr}
                        onChange={(event) =>
                          patchForm({ ustIdnr: event.target.value })
                        }
                      />
                    </Field>
                    <Field label={profileCopy.accessLevel}>
                      <NativeComboboxSelect
                        className={interpreterSelectClass}
                        value={form.accessLevel}
                        onChange={(event) =>
                          patchForm({ accessLevel: event.target.value })
                        }
                      >
                        <option value="">{profileCopy.notSet}</option>
                        <option value="appointment_only">
                          {profileCopy.appointmentOnly}
                        </option>
                        <option value="medical_shared">
                          {profileCopy.medicalDataShared}
                        </option>
                        <option value="full">{profileCopy.fullAccess}</option>
                      </NativeComboboxSelect>
                    </Field>
                    <Field label={profileCopy.autoBlockPolicy}>
                      <NativeComboboxSelect
                        className={interpreterSelectClass}
                        value={form.autoBlockPolicy}
                        onChange={(event) =>
                          patchForm({ autoBlockPolicy: event.target.value })
                        }
                      >
                        <option value="">{profileCopy.notSet}</option>
                        <option value="immediate">{profileCopy.immediate}</option>
                        <option value="after_one_hour">
                          {profileCopy.afterOneHour}
                        </option>
                      </NativeComboboxSelect>
                    </Field>
                  </div>
                </Section>

                <InterpreterWorkloadSection
                  weeklyCapacityHours={form.weeklyCapacityHours}
                  onWeeklyCapacityHoursChange={(weeklyCapacityHours) =>
                    patchForm({ weeklyCapacityHours })
                  }
                  operations={operations}
                  operationsLoading={operationsLoading}
                  profileCopy={profileCopy}
                />

                <Section icon={Settings2} title={profileCopy.internalManagement}>
                  <div className="grid gap-3 md:grid-cols-2">
                    <Field label={profileCopy.internalNotes}>
                      <textarea
                        className={cn(
                          textareaClass,
                          "disabled:cursor-not-allowed disabled:bg-muted disabled:opacity-50",
                        )}
                        disabled={!canEditProfiles}
                        value={form.internalNotes}
                        onChange={(event) =>
                          patchForm({ internalNotes: event.target.value })
                        }
                      />
                    </Field>
                    <Field label={profileCopy.equipment}>
                      <Input
                        className={interpreterInputClass}
                        value={form.equipment}
                        onChange={(event) =>
                          patchForm({ equipment: event.target.value })
                        }
                      />
                    </Field>
                    <Field label={profileCopy.retentionDeleteAt}>
                      <Input
                        type="date"
                        className={interpreterInputClass}
                        value={form.retentionDeleteAt}
                        onChange={(event) =>
                          patchForm({ retentionDeleteAt: event.target.value })
                        }
                      />
                    </Field>
                    <Field label={profileCopy.erasureRequestStatus}>
                      <Input
                        className={interpreterInputClass}
                        value={form.erasureRequestStatus}
                        onChange={(event) =>
                          patchForm({ erasureRequestStatus: event.target.value })
                        }
                      />
                    </Field>
                  </div>
                </Section>
              </div>
            </ReadOnlyScope>
          </AdminSheetScaffold>
        </form>
      </SheetContent>
    </Sheet>
  );
}

export default InterpreterProfileSheet;
