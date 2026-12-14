import type { RefObject } from "react";
import { ArrowLeft, Search, ShieldCheck, X } from "lucide-react";

import { Input } from "@/components/ui/input";
import type { Translations } from "@/lib/i18n";
import { cn } from "@/lib/utils";

import { initials, roleDisplay } from "../model/chat-model";
import type { ChatConnectionStatus } from "../model/chat-page-state";
import { ChatVideoCallButton } from "./chat-video-call-button";

export function ChatThreadHeader({
  t,
  activePeer,
  activeName,
  activeRole,
  effectivePatientId,
  connectionStatus,
  mobileSearchOpen,
  messageSearch,
  messageSearchInputRef,
  onCloseConversation,
  onToggleMobileSearch,
  onMessageSearchChange,
  onVideoCallPatientRequired,
}: {
  t: Translations;
  activePeer: string;
  activeName: string;
  activeRole: string;
  effectivePatientId: string | undefined;
  connectionStatus: ChatConnectionStatus;
  mobileSearchOpen: boolean;
  messageSearch: string;
  messageSearchInputRef: RefObject<HTMLInputElement | null>;
  onCloseConversation: () => void;
  onToggleMobileSearch: () => void;
  onMessageSearchChange: (value: string) => void;
  onVideoCallPatientRequired: () => void;
}) {
  return (
    <>
      <div className="flex shrink-0 items-center justify-between gap-2 border-b px-2.5 py-2 sm:gap-3 sm:px-3">
        <div className="flex min-w-0 flex-1 items-center gap-2.5 sm:gap-3">
          <button
            type="button"
            aria-label={t.chat_title}
            className="flex size-11 shrink-0 items-center justify-center rounded-lg text-muted-foreground transition-colors hover:bg-muted hover:text-foreground md:hidden"
            onClick={onCloseConversation}
          >
            <ArrowLeft className="size-4" />
          </button>
          <div className="flex size-9 shrink-0 items-center justify-center rounded-full bg-primary/10 text-xs font-semibold text-primary">
            {initials(activeName)}
          </div>
          <div className="min-w-0 flex-1">
            <p className="truncate text-sm font-semibold leading-tight">{activeName}</p>
            <p className="mt-0.5 flex min-w-0 items-center gap-1.5 text-xs text-muted-foreground sm:text-[10px]">
              <span className="min-w-0 truncate">{roleDisplay(activeRole, t)}</span>
              <span aria-hidden="true" className="shrink-0">
                ·
              </span>
              <span
                className="inline-flex shrink-0 items-center gap-1"
                title={t.chat_server_encryption_hint}
              >
                <ShieldCheck className="size-3.5 sm:size-3" aria-hidden="true" />
                <span className="hidden sm:inline">{t.chat_server_encryption_label}</span>
              </span>
            </p>
            <p
              className={cn(
                "truncate text-[11px] text-muted-foreground sm:text-[10px]",
                connectionStatus === "connected" && "hidden sm:block",
              )}
              aria-live="polite"
              title={
                connectionStatus !== "connected"
                  ? t.chat_connection_polling
                  : t.uiText.chat_connection_own_hint
              }
            >
              {connectionStatus === "connected"
                ? t.chat_connection_connected
                : connectionStatus === "reconnecting"
                  ? t.chat_connection_reconnecting
                  : connectionStatus === "offline"
                    ? t.chat_connection_offline
                    : t.chat_connection_connecting}
            </p>
          </div>
        </div>
        <ChatVideoCallButton
          peerId={activePeer}
          patientId={effectivePatientId}
          onPatientRequired={onVideoCallPatientRequired}
        />
        <button
          type="button"
          aria-label={t.chat_search_messages}
          aria-expanded={mobileSearchOpen || Boolean(messageSearch)}
          data-testid="chat-mobile-search-toggle"
          onClick={onToggleMobileSearch}
          className={cn(
            "flex size-11 shrink-0 items-center justify-center rounded-lg text-muted-foreground transition-colors hover:bg-muted hover:text-foreground md:hidden [@media(max-height:520px)]:flex",
            (mobileSearchOpen || Boolean(messageSearch)) && "bg-muted text-foreground",
          )}
        >
          {mobileSearchOpen || Boolean(messageSearch) ? (
            <X className="size-4" />
          ) : (
            <Search className="size-4" />
          )}
        </button>
      </div>

      <div
        className={cn(
          "shrink-0 border-b px-3 py-2 sm:px-5",
          mobileSearchOpen || Boolean(messageSearch)
            ? "block"
            : "hidden md:block [@media(max-height:520px)]:hidden",
        )}
      >
        <div className="relative">
          <Search className="pointer-events-none absolute left-3 top-1/2 size-4 -translate-y-1/2 text-muted-foreground sm:size-3.5" />
          <Input
            ref={messageSearchInputRef}
            value={messageSearch}
            onChange={(event) => onMessageSearchChange(event.target.value)}
            placeholder={t.chat_search_messages}
            aria-label={t.chat_search_messages}
            className="h-11 rounded-lg pl-9 pr-10 text-base md:h-9 md:pr-3 md:text-sm pointer-coarse:h-11 pointer-coarse:pr-11 pointer-coarse:text-base"
          />
          {messageSearch ? (
            <button
              type="button"
              aria-label={t.common_close}
              onClick={() => onMessageSearchChange("")}
              className="absolute right-0.5 top-1/2 flex size-11 -translate-y-1/2 items-center justify-center rounded-md text-muted-foreground hover:bg-muted hover:text-foreground md:size-8 pointer-coarse:size-11"
            >
              <X className="size-4" />
            </button>
          ) : null}
        </div>
        <p className="mt-1 text-xs text-muted-foreground sm:text-[10px]">
          {t.chat_search_loaded_history}
        </p>
      </div>
    </>
  );
}
