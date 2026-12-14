import {
  Suspense,
  lazy,
  useCallback,
  useDeferredValue,
  useEffect,
  useMemo,
  useState,
} from "react";
import { Plus, RefreshCcw } from "lucide-react";
import { useParams } from "react-router-dom";

import { Banner, PageHeader } from "@/components/ui-shell";
import { Button } from "@/components/ui/button";
import { useAuth } from "@/lib/auth";
import { useLang } from "@/lib/i18n";
import { hasCapability } from "@/lib/permissions";
import { canEditInterpreterProfiles } from "@/pages/interpreters.model";

import { fetchInterpreters } from "./data/interpreters-api";
import { staffPageCopy, translatedLoadError } from "./model/copy";
import type { InterpreterProfile, InterpreterRecord } from "./model/types";
import { InterpretersTableSection } from "./ui/sections/interpreters-table-section";

const LazyCreateInterpreterSheet = lazy(
  () => import("./ui/sheets/create-interpreter-sheet"),
);

const LazyInterpreterProfileSheet = lazy(
  () => import("./ui/sheets/interpreter-profile-sheet"),
);

export function InterpretersPage() {
  const { lang } = useLang();
  const copy = useMemo(() => staffPageCopy(lang), [lang]);
  const { interpreterId } = useParams();
  const { user } = useAuth();

  const [items, setItems] = useState<InterpreterRecord[]>([]);
  const [selectedId, setSelectedId] = useState("");
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState("");
  const [notice, setNotice] = useState("");
  const [search, setSearch] = useState("");
  const [statusFilter, setStatusFilter] = useState("");
  const [contractFilter, setContractFilter] = useState("");
  const [createAccountOpen, setCreateAccountOpen] = useState(false);

  const canEditProfiles = canEditInterpreterProfiles(user?.role);
  const canCreateUserAccounts = hasCapability(user, "users.manage");
  const canCreateProfiles =
    canCreateUserAccounts || hasCapability(user, "interpreters.manage");
  const canManageFinance =
    user?.role === "ceo" || hasCapability(user, "interpreters.manage");
  const deferredSearch = useDeferredValue(search);

  const selected = useMemo(
    () => items.find((item) => item.id === selectedId) ?? null,
    [items, selectedId],
  );
  const isEditingOwnProfile = Boolean(
    selected && user?.id && selected.id === user.id,
  );

  const loadItems = useCallback(async () => {
    setLoading(true);
    setError("");
    try {
      const data = await fetchInterpreters({
        search: deferredSearch,
        status: statusFilter,
        contractType: contractFilter,
      });
      setItems(data);
      setSelectedId((current) => {
        if (interpreterId && data.some((item) => item.id === interpreterId)) {
          return interpreterId;
        }
        if (data.some((item) => item.id === current)) {
          return current;
        }
        return "";
      });
    } catch (loadError) {
      setItems([]);
      setError(translatedLoadError(loadError, copy.listLoadFailed));
    } finally {
      setLoading(false);
    }
  }, [
    contractFilter,
    copy.listLoadFailed,
    deferredSearch,
    interpreterId,
    statusFilter,
  ]);

  useEffect(() => {
    void loadItems();
  }, [loadItems]);

  const handleCreated = useCallback(
    (created: InterpreterRecord, noticeMessage: string) => {
      setItems((current) => [
        created,
        ...current.filter((item) => item.id !== created.id),
      ]);
      setSelectedId(created.id);
      setCreateAccountOpen(false);
      setError("");
      setNotice(noticeMessage);
    },
    [],
  );

  const handleProfileUpdated = useCallback(
    (id: string, profile: InterpreterProfile) => {
      setItems((current) =>
        current.map((item) => (item.id === id ? { ...item, profile } : item)),
      );
    },
    [],
  );

  return (
    <div className="space-y-4">
      <div className="flex w-full flex-col gap-4">
        <PageHeader
          title={copy.title}
          description={copy.subtitle}
          actions={
            <>
              {canCreateProfiles ? (
                <Button
                  type="button"
                  className="h-9 rounded-lg gap-1.5 px-3.5"
                  onClick={() => setCreateAccountOpen(true)}
                >
                  <Plus className="size-4" />
                  {canCreateUserAccounts
                    ? copy.newInternalEmployee
                    : copy.newExternalInterpreter}
                </Button>
              ) : null}
              <Button
                type="button"
                variant="outline"
                className="h-9 rounded-lg gap-1.5 bg-card px-3.5"
                onClick={() => void loadItems()}
                disabled={loading}
              >
                <RefreshCcw className="size-4" />
                {copy.refresh}
              </Button>
            </>
          }
        />

        {error ? (
          <Banner tone="error" withIcon>
            {error}
          </Banner>
        ) : null}
        {notice ? (
          <div className="rounded-lg border border-emerald-300 bg-emerald-50 px-4 py-3 text-sm text-emerald-700">
            {notice}
          </div>
        ) : null}

        <InterpretersTableSection
          items={items}
          loading={loading}
          selectedId={selectedId}
          onSelect={setSelectedId}
          search={search}
          deferredSearch={deferredSearch}
          onSearchChange={setSearch}
          statusFilter={statusFilter}
          onStatusFilterChange={setStatusFilter}
          contractFilter={contractFilter}
          onContractFilterChange={setContractFilter}
          copy={copy}
        />

        {createAccountOpen ? (
          <Suspense fallback={null}>
            <LazyCreateInterpreterSheet
              canCreateUserAccounts={canCreateUserAccounts}
              copy={copy}
              onClose={() => setCreateAccountOpen(false)}
              onCreated={handleCreated}
            />
          </Suspense>
        ) : null}

        {selected ? (
          <Suspense fallback={null}>
            <LazyInterpreterProfileSheet
              key={selected.id}
              selected={selected}
              canEditProfiles={canEditProfiles}
              canManageFinance={canManageFinance}
              isEditingOwnProfile={isEditingOwnProfile}
              copy={copy}
              onClose={() => setSelectedId("")}
              onProfileUpdated={handleProfileUpdated}
            />
          </Suspense>
        ) : null}
      </div>
    </div>
  );
}
