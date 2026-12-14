import { useMemo, useState, type ReactNode } from "react";
import { ArrowUpRight, ChevronDown, ContactRound, UsersRound } from "lucide-react";

import { DataTablePager } from "@/components/data-table/data-table-pager";
import { DataTableSurface } from "@/components/data-table/data-table-surface";
import type { ColumnDef } from "@/components/data-table/types";
import { countryNameForDisplay } from "@/components/ui/country-select";
import { SectionHeading } from "@/components/ui/section-heading";
import { useLang } from "@/lib/i18n";
import { cn } from "@/lib/utils";

import { weeklyAvailabilityBadgeClass } from "../../appearance/providers-page-appearance";
import {
  compactDateTime,
  formatWeeklyAvailabilityDisplayItems,
  patientLabel,
  providerWebsiteHref,
} from "../../model/list-model";
import {
  contactTypeDisplay,
  LINKED_PATIENTS_PAGE_SIZE,
  patientProfileHref,
  providerContactNames,
} from "../../model/providers-page-helpers";
import type { LinkedPatient, ProviderDetail } from "../../model/types";

export function ProviderWebsiteValue({
  value,
  fallback,
}: {
  value: string | null | undefined;
  fallback: string;
}) {
  const text = (value ?? "").trim();
  if (!text) return <>{fallback}</>;
  const href = providerWebsiteHref(text);
  if (!href) return <>{text}</>;
  return (
    <a href={href} target="_blank" rel="noopener noreferrer" className="underline-offset-2 hover:underline">
      {text}
    </a>
  );
}

function withUniqueKeys<T>(
  items: T[],
  getBaseKey: (item: T) => string,
): Array<{ key: string; item: T }> {
  const counts = new Map<string, number>();
  return items.map((item) => {
    const base = getBaseKey(item);
    const nextCount = (counts.get(base) ?? 0) + 1;
    counts.set(base, nextCount);
    return {
      key: nextCount === 1 ? base : `${base}#${nextCount}`,
      item,
    };
  });
}

const linkedPatientRowId = (patient: LinkedPatient) => patient.id;

export function ReadOnlyLine(props: {
  label: ReactNode;
  value: ReactNode;
  wrap?: boolean;
}) {
  const { label, value } = props;
  const wrap = props.wrap ?? false;
  return (
    <div className="flex min-w-0 items-center gap-3 py-2">
      <span className="shrink-0 text-sm text-muted-foreground">{label}</span>
      <span className="h-px min-w-6 flex-1 bg-border/70" />
      <span
        className={cn(
          "min-w-0 text-right text-sm font-semibold text-foreground",
          wrap ? "max-w-[70%] break-words" : "max-w-[58%] break-words",
        )}
      >
        {value}
      </span>
    </div>
  );
}

export function LabelWithCount({ label, count }: { label: ReactNode; count: number }) {
  return (
    <span className="inline-flex items-center gap-1.5">
      <span>{label}</span>
      {count > 0 ? (
        <span className="rounded-full border border-border bg-card px-1.5 py-0.5 text-[10px] font-semibold leading-none text-foreground">
          {count}
        </span>
      ) : null}
    </span>
  );
}

export function WeeklyAvailabilityBadgeList({
  value,
  className,
}: {
  value: string | null | undefined;
  className?: string;
}) {
  const { t, lang } = useLang();
  const rows = formatWeeklyAvailabilityDisplayItems(value, lang);
  if (rows.length === 0) {
    return <span className="text-sm text-muted-foreground">{t.common_not_set}</span>;
  }

  const keyedRows = withUniqueKeys(rows, (row) => `${row.day ?? "custom"}:${row.label}`);

  return (
    <div className={cn("flex flex-wrap gap-x-2 gap-y-2.5", className)}>
      {keyedRows.map(({ key, item: row }) => (
        <span
          key={key}
          className={cn(
            "whitespace-nowrap rounded-md border px-2.5 py-1 text-[11px] font-medium",
            weeklyAvailabilityBadgeClass(row.closed),
          )}
        >
          {row.label}
        </span>
      ))}
    </div>
  );
}

export function ReadOnlyAvailabilityLine({
  label,
  value,
}: {
  label: ReactNode;
  value: string | null | undefined;
}) {
  return (
    <div className="flex min-w-0 items-start gap-3 py-2">
      <span className="shrink-0 text-sm text-muted-foreground">{label}</span>
      <span className="mt-3 h-px min-w-6 flex-1 bg-border/70" />
      <div className="min-w-0 max-w-[70%] flex-1">
        <WeeklyAvailabilityBadgeList value={value} className="max-w-md gap-x-1.5 gap-y-1.5" />
      </div>
    </div>
  );
}

export function ReadOnlyContacts(props: {
  contacts: {
    contact_kind: string;
    contact_type: string;
    value: string;
    is_primary?: boolean;
    label?: string | null;
    department?: string | null;
  }[] | undefined;
  fallbackPhone?: string | null;
  fallbackEmail?: string | null;
  columns?: 1 | 2;
}) {
  const { contacts, fallbackPhone, fallbackEmail } = props;
  const columns = props.columns ?? 1;
  const { t } = useLang();
  const items = [
    ...(contacts ?? []),
    ...(fallbackPhone && !(contacts ?? []).some((contact) => contact.contact_kind === "phone")
      ? [{ contact_kind: "phone", contact_type: "work", value: fallbackPhone, is_primary: true }]
      : []),
    ...(fallbackEmail && !(contacts ?? []).some((contact) => contact.contact_kind === "email")
      ? [{ contact_kind: "email", contact_type: "work", value: fallbackEmail, is_primary: true }]
      : []),
  ].filter((contact) => contact.value);

  if (items.length === 0) {
    return <p className="text-sm text-muted-foreground">{t.common_not_set}</p>;
  }

  const keyedContacts = withUniqueKeys(
    items,
    (contact) =>
      `${contact.contact_kind}:${contact.contact_type}:${contact.value}:${contact.label ?? ""}:${contact.department ?? ""}`,
  );

  return (
    <div
      className={cn(
        "gap-y-1",
        columns === 2 ? "grid gap-x-8 lg:grid-cols-2" : "space-y-1",
      )}
    >
      {keyedContacts.map(({ key, item: contact }) => (
        <ReadOnlyLine
          key={key}
          label={[
            contact.contact_kind === "email" ? t.field_email : t.field_phone,
            contactTypeDisplay(contact.contact_type, t),
            ...providerContactNames(contact),
          ].join(" / ")}
          value={contact.value}
        />
      ))}
    </div>
  );
}

export function localizedProviderMeta(
  provider: Pick<ProviderDetail, "address_city" | "address_country">,
  lang: "de" | "ru",
) {
  return [
    provider.address_city,
    countryNameForDisplay(provider.address_country, lang),
  ].filter(Boolean).join(", ");
}

export function providerFullAddressLine(detail: ProviderDetail, lang: "de" | "ru") {
  const cityLine = [detail.address_zip, detail.address_city]
    .filter(Boolean)
    .join(" ");
  return [
    detail.address_supplement,
    detail.address_street,
    cityLine,
    countryNameForDisplay(detail.address_country, lang),
  ]
    .filter(Boolean)
    .join(", ");
}

export function linkedPatientAddress(
  patient: Pick<
    LinkedPatient,
    "address_supplement" | "address_street" | "address_city" | "address_zip" | "address_country"
  >,
  lang: "de" | "ru",
) {
  const cityLine = [patient.address_zip, patient.address_city].filter(Boolean).join(" ");
  return [
    patient.address_supplement,
    patient.address_street,
    cityLine,
    countryNameForDisplay(patient.address_country, lang),
  ]
    .filter(Boolean)
    .join(", ");
}

export function PatientProfileLink({
  patient,
  children,
  className,
}: {
  patient: Pick<LinkedPatient, "id">;
  children: ReactNode;
  className?: string;
}) {
  return (
    <a
      href={patientProfileHref(patient.id)}
      target="_blank"
      rel="noopener noreferrer"
      className={cn(
        "inline-flex min-w-0 items-center gap-1.5 rounded-md text-left font-semibold text-foreground transition hover:text-[var(--brand)] focus:outline-none focus:ring-2 focus:ring-ring/30",
        className,
      )}
      onClick={(event) => event.stopPropagation()}
    >
      <span className="min-w-0 truncate">{children}</span>
      <ArrowUpRight className="size-3.5 shrink-0" />
    </a>
  );
}

export function PaginatedLinkedPatientsGrid(props: {
  patients: LinkedPatient[];
  className?: string;
  cardClassName?: string;
  pageSize?: number;
  toolbarTitle?: string;
  emptyState?: ReactNode;
}) {
  const { patients, className, toolbarTitle, emptyState } = props;
  const pageSize = props.pageSize ?? LINKED_PATIENTS_PAGE_SIZE;
  const { t, lang } = useLang();
  const [pageIndex, setPageIndex] = useState(0);
  const totalPages = Math.max(1, Math.ceil(patients.length / pageSize));
  const safePageIndex = Math.min(pageIndex, totalPages - 1);
  const pageStart = safePageIndex * pageSize;
  const pagePatients = patients.slice(pageStart, pageStart + pageSize);

  const columns = useMemo<ColumnDef<LinkedPatient>[]>(
    () => [
      {
        id: "patient",
        label: t.orders_patient,
        accessor: (patient) => patientLabel(patient),
        sortable: true,
        searchable: true,
        required: true,
        width: 230,
        render: (patient) => (
          <PatientProfileLink patient={patient} className="max-w-full font-mono text-xs">
            {patientLabel(patient)}
          </PatientProfileLink>
        ),
      },
      {
        id: "address",
        label: t.uiText["patients_address"] ?? "patients_address",
        accessor: (patient) => linkedPatientAddress(patient, lang) ?? "",
        searchable: true,
        width: 260,
        render: (patient) => {
          const address = linkedPatientAddress(patient, lang);
          return address ? (
            <span className="block truncate text-xs text-foreground" title={address}>
              {address}
            </span>
          ) : (
            <span className="text-xs text-muted-foreground">{t.common_not_set}</span>
          );
        },
      },
      {
        id: "appointments",
        label: t.appointments_title,
        accessor: (patient) => patient.appointment_count,
        sortable: true,
        width: 110,
        render: (patient) => (
          <span className="block text-right font-mono text-xs tabular-nums text-foreground">
            {patient.appointment_count}
          </span>
        ),
      },
      {
        id: "leistungen",
        label: t.providers_services,
        accessor: (patient) => patient.leistung_count,
        sortable: true,
        width: 110,
        render: (patient) => (
          <span className="block text-right font-mono text-xs tabular-nums text-foreground">
            {patient.leistung_count}
          </span>
        ),
      },
      {
        id: "last_interaction",
        label: t.uiText["providers_last_interaction"] ?? "providers_last_interaction",
        accessor: (patient) => patient.last_interaction_at,
        sortable: true,
        width: 170,
        render: (patient) => (
          <span className="font-mono text-xs tabular-nums text-muted-foreground">
            {compactDateTime(patient.last_interaction_at, t.common_not_set)}
          </span>
        ),
      },
    ],
    [lang, t],
  );

  return (
    <div className={className}>
      <DataTableSurface
        rows={pagePatients}
        columns={columns}
        rowId={linkedPatientRowId}
        dictionary={t as unknown as Record<string, string>}
        emptyState={emptyState}
        toolbarStart={
          toolbarTitle ? (
            <>
              <span className="flex shrink-0 items-center gap-2 self-center text-[13px] font-semibold tracking-tight text-foreground">
                <SectionHeading icon={ContactRound}>{toolbarTitle}</SectionHeading>
              </span>
              <span aria-hidden className="mx-1 h-4 w-px shrink-0 self-center bg-border" />
            </>
          ) : undefined
        }
        toolbarAfter={
          <DataTablePager
            pageIndex={safePageIndex}
            pageSize={pageSize}
            totalPages={totalPages}
            totalRows={patients.length}
            previousLabel={t.pagination_previous}
            nextLabel={t.pagination_next}
            onPageChange={setPageIndex}
          />
        }
      />
    </div>
  );
}

export function CollapsibleLinkedPatientsPanel({
  patients,
  cardClassName,
  emptyContent,
}: {
  patients: LinkedPatient[];
  cardClassName?: string;
  emptyContent?: ReactNode;
}) {
  const { t } = useLang();
  const l = (key: string) => t.uiText[key] ?? key;
  const [open, setOpen] = useState(true);

  return (
    <div>
      <button
        type="button"
        className="flex w-full items-center justify-between gap-3 rounded-lg text-left transition hover:text-[var(--brand)] focus:outline-none focus:ring-2 focus:ring-ring/30"
        aria-expanded={open}
        onClick={(event) => {
          event.stopPropagation();
          setOpen((current) => !current);
        }}
      >
        <span className="flex min-w-0 items-center gap-2">
          <SectionHeading icon={UsersRound}>{l("providers_linked_patients")}</SectionHeading>
          <span className="shrink-0 rounded-full border border-border bg-card px-2 py-0.5 text-[11px] font-semibold leading-none text-muted-foreground">
            {patients.length}
          </span>
        </span>
        <ChevronDown
          className={cn(
            "size-4 shrink-0 text-muted-foreground transition-transform",
            open && "rotate-180",
          )}
        />
      </button>
      {open ? (
        patients.length === 0 ? (
          emptyContent ?? (
            <p className="mt-2 text-sm text-muted-foreground">{t.providers_no_patients}</p>
          )
        ) : (
          <PaginatedLinkedPatientsGrid
            patients={patients}
            className="mt-3"
            cardClassName={cardClassName}
          />
        )
      ) : null}
    </div>
  );
}

export function DoctorLinkedPatientsSection({ patients }: { patients: LinkedPatient[] }) {
  return (
    <div className="rounded-xl bg-card p-3">
      <CollapsibleLinkedPatientsPanel patients={patients} />
    </div>
  );
}
