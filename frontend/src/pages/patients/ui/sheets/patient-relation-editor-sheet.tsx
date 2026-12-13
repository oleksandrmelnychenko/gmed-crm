import { Network, NotebookPen, UsersRound, Wallet } from "lucide-react";
import { NativeComboboxSelect } from "@/components/ui/combobox-select";
import {
  memo,
  useCallback,
  useDeferredValue,
  useEffect,
  useMemo,
  useReducer,
  useRef,
  type FormEvent,
} from "react";

import { Button } from "@/components/ui/button";
import { CitizenshipMultiSelect, citizenshipFieldLabel } from "@/components/ui/citizenship-multi-select";
import { CountrySelect } from "@/components/ui/country-select";
import { appDateKey } from "@/lib/app-time-zone";
import { Input } from "@/components/ui/input";
import { toast } from "@/components/ui/toast";
import {
  Banner,
  Field as FormField,
  checkboxClass,
  inputClass,
  selectClass,
} from "@/components/ui-shell";
import { EmailDomainWarning, knownNoMailEmailError } from "@/components/email-domain-warning";
import { isValidEmailAddress } from "@/lib/contact-validation";
import { useLang } from "@/lib/i18n";

import { usePatientLookupOptions } from "../../data/use-patient-lookup-options";
import { upsertPatientRelation } from "../../data/patient-detail-mutations";
import {
  formatRelatedPatientName,
  formatRelatedPatientOption,
  usePatientDetailLabels,
} from "../../model/detail-model";
import type { RelationItem } from "../../model/detail-tab-types";
import type { PatientDetail } from "../../model/list-model";
import { apiFetch } from "@/lib/api";
import {
  blankRelationForm,
  relationFormToPayload,
  relationNameSuggestsOrganisation,
  relationToForm,
  type RelationFormState,
} from "../../model/sheet-forms";
import { PatientFormSection as FormSection } from "../shared/patient-form-primitives";
import { PatientSheetScaffold } from "../shared/patient-sheet-scaffold";

const RELATION_TYPE_OPTIONS = [
  "spouse",
  "wife",
  "husband",
  "parent",
  "mother",
  "father",
  "child",
  "sibling",
  "relative",
  "guardian",
  "ward",
  "caregiver",
  "friend",
  "other",
] as const;

type PatientRelationEditorSheetProps = {
  open: boolean;
  patientId: string | undefined;
  selfPatientId: string;
  canManageRelations: boolean;
  editingRelation: RelationItem | null;
  dictionary: Record<string, string>;
  textareaClassName: string;
  onOpenChange: (open: boolean) => void;
  onSaved: () => void;
  onError: (message: string) => void;
};


type RelationEditorState = {
  form: RelationFormState;
  busy: boolean;
  patientSearch: string;
  error: string;
  /** Staff set the organisation box themselves; the name no longer suggests it. */
  organisationTouched: boolean;
};

type RelationEditorPatch =
  | Partial<RelationEditorState>
  | ((current: RelationEditorState) => Partial<RelationEditorState>);

function createRelationEditorState(): RelationEditorState {
  return {
    form: blankRelationForm(),
    busy: false,
    patientSearch: "",
    error: "",
    organisationTouched: false,
  };
}

function relationEditorReducer(
  state: RelationEditorState,
  patch: RelationEditorPatch,
): RelationEditorState {
  return {
    ...state,
    ...(typeof patch === "function" ? patch(state) : patch),
  };
}

type PatientRelationEditorFooterProps = {
  busy: boolean;
  dictionary: Record<string, string>;
  onCancel: () => void;
};

function PatientRelationEditorFooter({
  busy,
  dictionary,
  onCancel,
}: PatientRelationEditorFooterProps) {
  return (
    <>
      <Button
        type="button"
        variant="outline"
        size="sm"
        className="h-8 rounded-lg"
        onClick={onCancel}
      >
        {dictionary.common_cancel}
      </Button>
      <Button
        type="submit"
        size="sm"
        className="h-8 rounded-lg gap-1.5"
        disabled={busy}
      >
        {busy ? <span className="size-3.5 animate-spin rounded-full border-2 border-current border-t-transparent" /> : null}
        {dictionary.common_save}
      </Button>
    </>
  );
}

function PatientRelationEditorSheet({
  open,
  patientId,
  selfPatientId,
  canManageRelations,
  editingRelation,
  dictionary,
  textareaClassName,
  onOpenChange,
  onSaved,
  onError,
}: PatientRelationEditorSheetProps) {
  const { patientRelationTypeLabel } = usePatientDetailLabels();
  const { t, lang } = useLang();
  const tx = (ru: string, de: string) => (lang === "de" ? de : ru);
  const l = (key: string) => t.uiText[key] ?? key;
  const [relationState, dispatchRelationState] = useReducer(
    relationEditorReducer,
    undefined,
    createRelationEditorState,
  );
  const { form, busy, patientSearch, error } = relationState;
  const submitInFlightRef = useRef(false);
  const deferredPatientSearch = useDeferredValue(patientSearch);
  const { patientOptions, patientOptionsLoading } = usePatientLookupOptions({
    enabled: open && canManageRelations,
    search: deferredPatientSearch,
  });
  useEffect(() => {
    if (!open) {
      dispatchRelationState({
        form: blankRelationForm(),
        busy: false,
        patientSearch: "",
        error: "",
        organisationTouched: false,
      });
      return;
    }

    dispatchRelationState({
      form: editingRelation ? relationToForm(editingRelation) : blankRelationForm(),
      patientSearch: "",
      error: "",
      // A saved relation keeps its answer; only a new one follows the typed name.
      organisationTouched: Boolean(editingRelation),
    });
  }, [editingRelation, open]);

  // The server already filters by `search`; just drop the patient being edited.
  const comboboxPatients = useMemo(
    () => patientOptions.filter((option) => option.id !== selfPatientId),
    [patientOptions, selfPatientId],
  );

  const selectedRelatedPatient = useMemo(
    () => patientOptions.find((option) => option.id === form.relatedPatientId) ?? null,
    [form.relatedPatientId, patientOptions],
  );

  // In edit mode the linked patient may be inactive / outside the current search
  // results; expose its option (and label) so the selection always renders.
  const editingLinkedOption =
    editingRelation?.related_patient_id &&
    !comboboxPatients.some((option) => option.id === editingRelation.related_patient_id)
      ? {
          id: editingRelation.related_patient_id,
          label: editingRelation.related_patient_pid
            ? `${editingRelation.related_patient_pid} · ${editingRelation.related_display_name || editingRelation.related_name}`
            : editingRelation.related_display_name || editingRelation.related_name,
        }
      : null;

  const handleSubmit = useCallback(
    async (event: FormEvent<HTMLFormElement>) => {
      event.preventDefault();
      if (busy || submitInFlightRef.current) return;
      if (!patientId) {
        dispatchRelationState({ error: dictionary.common_failed_create });
        return;
      }
      if (!form.relatedPatientId && !form.relatedName.trim()) {
        dispatchRelationState({
          error: `${t.patient_relation_name}: ${t.cf_required}`,
        });
        return;
      }
      if (form.email.trim() && !isValidEmailAddress(form.email)) {
        dispatchRelationState({ error: t.login_error_email_invalid });
        return;
      }
      const relationNoMail = knownNoMailEmailError(form.email, lang);
      if (relationNoMail) {
        dispatchRelationState({ error: relationNoMail });
        return;
      }

      submitInFlightRef.current = true;
      dispatchRelationState({ busy: true, error: "" });
      onError("");
      try {
        const selectedPatientName = selectedRelatedPatient
          ? formatRelatedPatientName(selectedRelatedPatient)
          : null;
        const payload = relationFormToPayload(form, selectedPatientName ?? form.relatedName);
        await upsertPatientRelation(patientId, payload, editingRelation?.id);
        toast.success(dictionary.common_active);
        onOpenChange(false);
        onSaved();
      } catch (submitError) {
        dispatchRelationState({
          error:
            submitError instanceof Error
              ? submitError.message
              : dictionary.common_failed_update,
        });
      } finally {
        submitInFlightRef.current = false;
        dispatchRelationState({ busy: false });
      }
    },
    [
      busy,
      dictionary,
      editingRelation,
      form,
      lang,
      onError,
      onOpenChange,
      onSaved,
      patientId,
      selectedRelatedPatient,
      t,
    ],
  );

  return (
    <PatientSheetScaffold
      icon={UsersRound}
      open={open}
      onOpenChange={onOpenChange}
      presentation="dialog"
      width="default"
      onSubmit={handleSubmit}
      title={
        editingRelation
          ? t.patient_relation_title_edit
          : t.patient_relation_title_add
      }
      bodyClassName="space-y-3 bg-muted px-3 py-3 sm:px-4"
      footer={
        <PatientRelationEditorFooter
          busy={busy}
          dictionary={dictionary}
          onCancel={() => onOpenChange(false)}
        />
      }
    >
      {error ? <Banner tone="error">{error}</Banner> : null}
      <FormSection icon={UsersRound} title={l("patients_linked_patient")}>
        <FormField
          label={t.patient_relation_link_patient}
          htmlFor="relation-linked-patient"
        >
          <NativeComboboxSelect
            id="relation-linked-patient"
            className={selectClass}
            value={form.relatedPatientId}
            searchPlaceholder={t.patient_relation_search_placeholder}
            onSearchChange={(query) =>
              dispatchRelationState({ patientSearch: query })
            }
            missingValueLabel={(value) =>
              editingRelation && value === editingRelation.related_patient_id
                ? editingRelation.related_display_name ||
                  editingRelation.related_name ||
                  value
                : value
            }
            onChange={(event) => {
              const nextPatientId = event.target.value;
              if (!nextPatientId) {
                // Unlink → standalone contact: clear the auto-filled name too.
                dispatchRelationState((current) => ({
                  form: { ...current.form, relatedPatientId: "", relatedName: "" },
                }));
                return;
              }
              const selectedPatient =
                patientOptions.find((option) => option.id === nextPatientId) ?? null;
              dispatchRelationState((current) => ({
                form: {
                  ...current.form,
                  relatedPatientId: nextPatientId,
                  relatedName: selectedPatient
                    ? formatRelatedPatientName(selectedPatient)
                    : current.form.relatedName,
                },
              }));
              // An existing patient (e.g. the father) brings his phone, e-mail and
              // address (owner 2026-12-13); fields staff already typed stay.
              void apiFetch<PatientDetail>(`/patients/${nextPatientId}`)
                .then((detail) => {
                  dispatchRelationState((current) => {
                    if (current.form.relatedPatientId !== nextPatientId) return {};
                    const keep = (value: string, next: string | null | undefined) =>
                      value.trim() ? value : (next ?? "").trim();
                    return {
                      form: {
                        ...current.form,
                        phone: keep(current.form.phone, detail.phone_primary),
                        email: keep(current.form.email, detail.email),
                        addressSupplement: keep(current.form.addressSupplement, detail.address_supplement),
                        addressStreet: keep(current.form.addressStreet, detail.address_street),
                        addressZip: keep(current.form.addressZip, detail.address_zip),
                        addressCity: keep(current.form.addressCity, detail.address_city),
                        addressCountry: keep(current.form.addressCountry, detail.address_country),
                      },
                    };
                  });
                })
                .catch(() => {});
            }}
          >
            <option value="">
              {t.patient_relation_standalone_contact}
            </option>
            {editingLinkedOption ? (
              <option value={editingLinkedOption.id}>{editingLinkedOption.label}</option>
            ) : null}
            {comboboxPatients.map((option) => (
              <option key={option.id} value={option.id}>
                {formatRelatedPatientOption(option)}
              </option>
            ))}
          </NativeComboboxSelect>
          {patientOptionsLoading ? (
            <p className="mt-1.5 text-[11.5px] leading-tight text-muted-foreground">
              {t.patient_relation_loading_directory}
            </p>
          ) : null}
        </FormField>
      </FormSection>

      <FormSection icon={Network} title={l("patients_relation_details")}>
        <div className="grid gap-3 md:grid-cols-2">
          <FormField label={t.patient_relation_name} htmlFor="relation-name">
            <Input
              id="relation-name"
              value={form.relatedName}
              onChange={(event) => {
                const relatedName = event.target.value;
                dispatchRelationState((current) => ({
                  form: {
                    ...current.form,
                    relatedName,
                    // A legal form in a new contact's name ticks the box until staff decide.
                    isOrganisation: current.organisationTouched
                      ? current.form.isOrganisation
                      : relationNameSuggestsOrganisation(relatedName),
                  },
                }));
              }}
              className={inputClass}
              placeholder={t.patient_relation_name_placeholder}
              disabled={Boolean(form.relatedPatientId)}
            />
          </FormField>

          <FormField label={t.patient_relation_type_label} htmlFor="relation-type">
            <NativeComboboxSelect
              id="relation-type"
              className={selectClass}
              value={form.relationType}
              onChange={(event) =>
                dispatchRelationState((current) => ({
                  form: { ...current.form, relationType: event.target.value },
                }))
              }
            >
              {RELATION_TYPE_OPTIONS.map((option) => (
                <option key={option} value={option}>
                  {patientRelationTypeLabel(option)}
                </option>
              ))}
            </NativeComboboxSelect>
          </FormField>

          <FormField label={t.patient_relation_phone} htmlFor="relation-phone">
            <Input
              id="relation-phone"
              value={form.phone}
              onChange={(event) =>
                dispatchRelationState((current) => ({
                  form: { ...current.form, phone: event.target.value },
                }))
              }
              className={inputClass}
              placeholder={t.patient_relation_phone_placeholder}
            />
          </FormField>

          <label className="flex min-h-9 items-center gap-2 self-end rounded-lg border border-input bg-muted/40 px-3 py-2 text-sm text-foreground">
            <input
              type="checkbox"
              className={checkboxClass}
              checked={form.isEmergencyContact}
              onChange={(event) =>
                dispatchRelationState((current) => ({
                  form: {
                    ...current.form,
                    isEmergencyContact: event.target.checked,
                  },
                }))
              }
            />
            {t.patient_relation_emergency_contact}
          </label>

          {/* A linked patient record is a person; only a separate contact can be an organisation. */}
          {form.relatedPatientId ? null : (
            <label className="flex min-h-9 items-center gap-2 rounded-lg border border-input bg-muted/40 px-3 py-2 text-sm text-foreground md:col-span-2">
              <input
                type="checkbox"
                className={checkboxClass}
                checked={form.isOrganisation}
                onChange={(event) => {
                  const isOrganisation = event.target.checked;
                  dispatchRelationState((current) => ({
                    form: { ...current.form, isOrganisation },
                    organisationTouched: true,
                  }));
                }}
              />
              {tx(
                "Организация (компания, фонд, страховая), а не частное лицо",
                "Organisation (Firma, Stiftung, Versicherung), keine Privatperson",
              )}
            </label>
          )}

          {/* A separate person's identity data (client decision 2026-11-02); a linked record keeps its own. */}
          {form.relatedPatientId || form.isOrganisation ? null : (
            <>
              <FormField label={tx("Дата рождения", "Geburtsdatum")} htmlFor="relation-birth-date">
                <Input
                  id="relation-birth-date"
                  type="date"
                  max={appDateKey()}
                  value={form.birthDate}
                  onChange={(event) =>
                    dispatchRelationState((current) => ({
                      form: { ...current.form, birthDate: event.target.value },
                    }))
                  }
                  className={inputClass}
                />
              </FormField>
              <FormField label={citizenshipFieldLabel(lang)} htmlFor="relation-citizenships">
                <CitizenshipMultiSelect
                  id="relation-citizenships"
                  value={form.citizenships}
                  lang={lang}
                  onChange={(citizenships) =>
                    dispatchRelationState((current) => ({
                      form: { ...current.form, citizenships },
                    }))
                  }
                />
              </FormField>
            </>
          )}
        </div>
      </FormSection>

      <FormSection icon={Wallet} title={tx("Счета и плательщик", "Rechnungen und Zahler")}>
        <div className="grid gap-3 sm:grid-cols-2">
          <FormField label={tx("E-mail для счетов", "E-Mail für Rechnungen")} htmlFor="relation-email">
            <Input
              id="relation-email"
              type="email"
              value={form.email}
              onChange={(event) =>
                dispatchRelationState((current) => ({
                  form: { ...current.form, email: event.target.value },
                }))
              }
              className={inputClass}
            />
            <EmailDomainWarning email={form.email} lang={lang} />
          </FormField>
          <FormField
            label={tx("Доп. строка адреса", "Adresszusatz")}
            htmlFor="relation-address-supplement"
          >
            <Input
              id="relation-address-supplement"
              value={form.addressSupplement}
              placeholder={tx(
                "напр. название школы, клиника и отделение, c/o",
                "z. B. Internat, Klinik & Abteilung, c/o",
              )}
              onChange={(event) =>
                dispatchRelationState((current) => ({
                  form: { ...current.form, addressSupplement: event.target.value },
                }))
              }
              className={inputClass}
            />
          </FormField>
          <FormField label={tx("Улица и дом", "Straße und Hausnummer")} htmlFor="relation-street">
            <Input
              id="relation-street"
              value={form.addressStreet}
              onChange={(event) =>
                dispatchRelationState((current) => ({
                  form: { ...current.form, addressStreet: event.target.value },
                }))
              }
              className={inputClass}
            />
          </FormField>
          <FormField label={tx("Индекс", "PLZ")} htmlFor="relation-zip">
            <Input
              id="relation-zip"
              value={form.addressZip}
              onChange={(event) =>
                dispatchRelationState((current) => ({
                  form: { ...current.form, addressZip: event.target.value },
                }))
              }
              className={inputClass}
            />
          </FormField>
          <FormField label={tx("Город", "Ort")} htmlFor="relation-city">
            <Input
              id="relation-city"
              value={form.addressCity}
              onChange={(event) =>
                dispatchRelationState((current) => ({
                  form: { ...current.form, addressCity: event.target.value },
                }))
              }
              className={inputClass}
            />
          </FormField>
          <FormField label={tx("Страна", "Land")}>
            {/* ISO code like every other address; an old free-text value stays selectable as written. */}
            <CountrySelect
              aria-label={tx("Страна", "Land")}
              value={form.addressCountry}
              lang={lang}
              className={selectClass}
              onChange={(code) =>
                dispatchRelationState((current) => ({
                  form: { ...current.form, addressCountry: code ?? "" },
                }))
              }
            />
          </FormField>
        </div>
        <label className="flex min-h-9 items-center gap-2 rounded-lg border border-input bg-muted/40 px-3 py-2 text-sm text-foreground">
          <input
            type="checkbox"
            className={checkboxClass}
            checked={form.isDefaultPayer}
            onChange={(event) =>
              dispatchRelationState((current) => ({
                form: { ...current.form, isDefaultPayer: event.target.checked },
              }))
            }
          />
          {tx(
            "Оплачивает счета пациента по умолчанию",
            "Zahlt die Rechnungen des Patienten standardmäßig",
          )}
        </label>
      </FormSection>

      <FormSection icon={NotebookPen} title={l("patients_additional")}>
        <FormField label={t.patient_relation_notes} htmlFor="relation-notes">
          <textarea
            id="relation-notes"
            className={textareaClassName}
            value={form.notes}
            onChange={(event) =>
              dispatchRelationState((current) => ({
                form: { ...current.form, notes: event.target.value },
              }))
            }
            placeholder={t.patient_relation_notes_placeholder}
          />
        </FormField>
      </FormSection>
    </PatientSheetScaffold>
  );
}

export const MemoizedPatientRelationEditorSheet = memo(PatientRelationEditorSheet);
