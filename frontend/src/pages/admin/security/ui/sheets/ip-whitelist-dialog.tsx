import type { FormEvent } from "react";
import { LoaderCircle, Network, Plus } from "lucide-react";

import { AdminSectionTitle } from "@/components/admin-page-patterns";
import { Banner, Field } from "@/components/ui-shell";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { useLang } from "@/lib/i18n";

import { SecurityDialog } from "../shared/security-primitives";

export interface IpWhitelistDialogProps {
  open: boolean;
  newCidr: string;
  newDesc: string;
  ipBusy: boolean;
  ipError: string;
  onOpenChange: (open: boolean) => void;
  onCidrChange: (value: string) => void;
  onDescChange: (value: string) => void;
  onSubmit: (event: FormEvent<HTMLFormElement>) => void;
}

export function IpWhitelistDialog({
  open,
  newCidr,
  newDesc,
  ipBusy,
  ipError,
  onOpenChange,
  onCidrChange,
  onDescChange,
  onSubmit,
}: IpWhitelistDialogProps) {
  const { t } = useLang();

  return (
    <SecurityDialog
      icon={Network}
      open={open}
      onOpenChange={onOpenChange}
      title={t.security_ip_add}
      onSubmit={onSubmit}
      footer={
        <>
          <Button
            type="button"
            variant="outline"
            className="h-8 rounded-lg text-xs"
            onClick={() => onOpenChange(false)}
          >
            {t.common_cancel}
          </Button>
          <Button
            type="submit"
            className="h-8 gap-1.5 rounded-lg px-3 text-xs"
            disabled={ipBusy}
          >
            {ipBusy ? (
              <LoaderCircle className="size-3.5 animate-spin" />
            ) : (
              <Plus className="size-3.5" />
            )}
            {t.security_ip_add}
          </Button>
        </>
      }
    >
      {ipError ? <Banner tone="error">{ipError}</Banner> : null}
      <section className="space-y-3 rounded-xl border border-border/60 bg-card p-3">
        <AdminSectionTitle icon={Network}>{t.security_ip_whitelist}</AdminSectionTitle>
        <Field label={t.security_ip_cidr} htmlFor="whitelist-cidr">
          <Input
            id="whitelist-cidr"
            required
            placeholder={t.security_ip_cidr_placeholder}
            value={newCidr}
            onChange={(event) => onCidrChange(event.target.value)}
            className="h-9 rounded-lg bg-field"
          />
        </Field>
        <Field label={t.security_ip_desc} htmlFor="whitelist-desc">
          <Input
            id="whitelist-desc"
            value={newDesc}
            onChange={(event) => onDescChange(event.target.value)}
            className="h-9 rounded-lg bg-field"
          />
        </Field>
      </section>
    </SecurityDialog>
  );
}
