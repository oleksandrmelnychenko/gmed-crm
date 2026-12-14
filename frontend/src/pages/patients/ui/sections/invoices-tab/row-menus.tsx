import { useEffect, useRef, useState } from "react";
import { MoreHorizontal, Plus } from "lucide-react";

import { Button } from "@/components/ui/button";
import type { useLang } from "@/lib/i18n";
import { cn } from "@/lib/utils";
import type { PatientServicePackageItem } from "../../../model/detail-tab-types";

import { moneyNumeric, type RowActionsMenuItem } from "./helpers";

export type PackageActionsMenuProps = {
  item: PatientServicePackageItem;
  t: ReturnType<typeof useLang>["t"];
  canDecide: boolean;
  approvalBusyKey: string;
  onDecision: (approvalStatus: "approved" | "declined") => void;
  onWithdrawApproved: () => void;
  onRecordConsumption: () => void;
};

export function PackageActionsMenu({
  item,
  t,
  canDecide,
  approvalBusyKey,
  onDecision,
  onWithdrawApproved,
  onRecordConsumption,
}: PackageActionsMenuProps) {
  const [open, setOpen] = useState(false);
  const rootRef = useRef<HTMLDivElement | null>(null);

  useEffect(() => {
    if (!open) return;
    const onPointerDown = (event: PointerEvent) => {
      if (!rootRef.current?.contains(event.target as Node)) {
        setOpen(false);
      }
    };
    window.addEventListener("pointerdown", onPointerDown);
    return () => window.removeEventListener("pointerdown", onPointerDown);
  }, [open]);

  const decisionBusy = (approvalStatus: "approved" | "declined") =>
    approvalBusyKey ===
    `${item.patient_service_package_id}:${item.package_item_id ?? "summary"}:${approvalStatus}`;
  const hasPendingOverage = moneyNumeric(item.pending_overage_quantity) > 0;
  const hasPendingDecision = canDecide && (item.pending_consumption_count ?? 0) > 0;
  const hasUnbilledApproved = canDecide && moneyNumeric(item.unbilled_approved_overage_quantity) > 0;

  return (
    <div
      ref={rootRef}
      className="relative"
      onClick={(event) => event.stopPropagation()}
    >
      <Button
        type="button"
        variant="ghost"
        size="icon-sm"
        className="size-7 rounded-full text-muted-foreground hover:text-foreground"
        aria-label={t.table_actions}
        aria-expanded={open}
        onClick={() => setOpen((current) => !current)}
      >
        <MoreHorizontal className="size-3.5" />
      </Button>
      {open ? (
        <div className="absolute right-0 top-8 z-40 w-60 rounded-lg border border-border bg-popover p-1 shadow-xl">
          {hasPendingDecision ? (
            <>
              <Button
                type="button"
                variant="ghost"
                size="sm"
                className="h-8 w-full justify-start rounded-md px-2.5 text-xs"
                disabled={decisionBusy("approved")}
                onClick={() => {
                  setOpen(false);
                  onDecision("approved");
                }}
              >
                {hasPendingOverage ? t.patient_invoices_approve_overage : t.patient_invoices_approve}
              </Button>
              <Button
                type="button"
                variant="ghost"
                size="sm"
                className="h-8 w-full justify-start rounded-md px-2.5 text-xs text-rose-700 hover:bg-rose-50 hover:text-rose-700"
                disabled={decisionBusy("declined")}
                onClick={() => {
                  setOpen(false);
                  onDecision("declined");
                }}
              >
                {t.patient_invoices_decline}
              </Button>
            </>
          ) : null}
          {hasUnbilledApproved ? (
            <Button
              type="button"
              variant="ghost"
              size="sm"
              className="h-8 w-full justify-start rounded-md px-2.5 text-xs text-rose-700 hover:bg-rose-50 hover:text-rose-700"
              data-testid="package-withdraw-approved-overage"
              onClick={() => {
                setOpen(false);
                onWithdrawApproved();
              }}
            >
              {t.patient_invoices_withdraw_approved_overage}
            </Button>
          ) : null}
          <Button
            type="button"
            variant="ghost"
            size="sm"
            className="h-8 w-full justify-start rounded-md px-2.5 text-xs"
            onClick={() => {
              setOpen(false);
              onRecordConsumption();
            }}
          >
            <Plus className="size-3.5" />
            {t.patient_invoices_record_consumption}
          </Button>
        </div>
      ) : null}
    </div>
  );
}

export function RowActionsMenu({
  label,
  items,
}: {
  label: string;
  items: RowActionsMenuItem[];
}) {
  const [open, setOpen] = useState(false);
  const rootRef = useRef<HTMLDivElement | null>(null);

  useEffect(() => {
    if (!open) return;
    const onPointerDown = (event: PointerEvent) => {
      if (!rootRef.current?.contains(event.target as Node)) {
        setOpen(false);
      }
    };
    window.addEventListener("pointerdown", onPointerDown);
    return () => window.removeEventListener("pointerdown", onPointerDown);
  }, [open]);

  return (
    <div
      ref={rootRef}
      className="relative"
      onClick={(event) => event.stopPropagation()}
    >
      <Button
        type="button"
        variant="ghost"
        size="icon-sm"
        className="size-7 rounded-full text-muted-foreground hover:text-foreground"
        aria-label={label}
        aria-expanded={open}
        onClick={() => setOpen((current) => !current)}
      >
        <MoreHorizontal className="size-3.5" />
      </Button>
      {open ? (
        <div className="absolute right-0 top-8 z-40 w-60 rounded-lg border border-border bg-popover p-1 shadow-xl">
          {items.map((item) => (
            <Button
              key={item.key}
              type="button"
              variant="ghost"
              size="sm"
              className={cn(
                "h-8 w-full justify-start rounded-md px-2.5 text-xs",
                item.className,
              )}
              disabled={item.disabled}
              onClick={() => {
                setOpen(false);
                item.onSelect();
              }}
            >
              {item.icon}
              {item.label}
            </Button>
          ))}
        </div>
      ) : null}
    </div>
  );
}
