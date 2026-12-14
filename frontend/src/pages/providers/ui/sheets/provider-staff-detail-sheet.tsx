import { BadgeInfo, ContactRound, StickyNote } from "lucide-react";

import { AdminSheetScaffold, SheetActionsFooter } from "@/components/admin-page-patterns";
import { Button } from "@/components/ui/button";
import { Sheet, SheetContent } from "@/components/ui/sheet";
import { Section } from "@/components/ui-shell";
import { useLang } from "@/lib/i18n";

import { useProviderListLabels } from "../../model/list-model";
import {
  useProvidersPageLanguageHelpers,
  type StaffDetailView,
} from "../../model/providers-page-helpers";
import type { ProviderStaffRoleItem } from "../../model/types";
import {
  ReadOnlyAvailabilityLine,
  ReadOnlyContacts,
  ReadOnlyLine,
} from "../shared/provider-detail-primitives";

export function ProviderStaffDetailSheet({
  open,
  view,
  staffRoles,
  canManage,
  onOpenChange,
  onEdit,
}: {
  open: boolean;
  view: StaffDetailView | null;
  staffRoles: ProviderStaffRoleItem[];
  canManage: boolean;
  onOpenChange: (open: boolean) => void;
  onEdit: (view: StaffDetailView) => void;
}) {
  const { staffRoleLabel } = useProvidersPageLanguageHelpers();
  const { humanizeCode, personGenderLabel } = useProviderListLabels();
  const { t, lang } = useLang();
  const l = (key: string) => t.uiText[key] ?? key;
  if (!view) return null;

  const staff = view.source === "provider" ? view.staff : null;
  const row = view.source === "catalog" ? view.row : null;
  const displayName = staff?.display_name ?? row?.display_name ?? row?.name ?? t.common_not_set;
  const providerName = view.source === "provider" ? view.providerName : row?.provider_name ?? "";
  const role = staff
    ? staffRoleLabel(staff.role, staffRoles, lang)
    : row?.role_name_de && lang === "de"
      ? row.role_name_de
      : row?.role_name_ru && lang === "ru"
        ? row.role_name_ru
        : row?.role_label || (row?.role_code ? staffRoleLabel(row.role_code, staffRoles, lang) : "");
  const contacts = staff?.contacts ?? row?.contacts;
  const phone = row?.phone;
  const email = row?.email;
  const openingHours = staff?.opening_hours ?? row?.opening_hours;
  const notes = staff?.notes ?? row?.notes;

  return (
    <Sheet open={open} onOpenChange={onOpenChange}>
      <SheetContent side="right" className="w-full border-l border-border p-0 sm:max-w-2xl">
        <AdminSheetScaffold
          icon={ContactRound}
          title={displayName}
          description={providerName}
          footer={
            canManage ? (
              <SheetActionsFooter>
                <Button
                  type="button"
                  variant="outline"
                  className="h-9 rounded-lg"
                  onClick={() => onOpenChange(false)}
                >
                  {t.common_cancel}
                </Button>
                <Button type="button" className="h-9 rounded-lg" onClick={() => onEdit(view)}>
                  {l("patients_edit")}
                </Button>
              </SheetActionsFooter>
            ) : null
          }
        >
          <div className="space-y-3 rounded-xl p-4">
            <Section icon={BadgeInfo} title={l("providers_staff_detail")}>
              <ReadOnlyLine label={l("patients_display_name")} value={displayName} wrap />
              <ReadOnlyLine label={l("providers_people_role")} value={role || t.common_not_set} />
              <ReadOnlyLine
                label={l("providers_staff_department")}
                value={(staff?.department ?? row?.department) || t.common_not_set}
              />
              <ReadOnlyLine label={t.patients_gender} value={personGenderLabel(staff?.gender ?? row?.gender ?? "unknown")} />
              <ReadOnlyLine label={t.users_status} value={humanizeCode(staff?.status ?? row?.status ?? "unknown")} />
              <ReadOnlyAvailabilityLine
                label={l("providers_opening_hours")}
                value={openingHours}
              />
            </Section>
            <Section icon={ContactRound} title={l("providers_contacts")}>
              <ReadOnlyContacts contacts={contacts} fallbackPhone={phone} fallbackEmail={email} />
            </Section>
            <Section icon={StickyNote} title={l("appointments_notes")}>
              <p className="whitespace-pre-wrap text-sm leading-6 text-foreground">
                {notes || t.common_not_set}
              </p>
            </Section>
          </div>
        </AdminSheetScaffold>
      </SheetContent>
    </Sheet>
  );
}

export default ProviderStaffDetailSheet;
