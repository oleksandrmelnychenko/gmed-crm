import { MessageSquare, MessageSquarePlus, Search } from "lucide-react";

import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { SectionHeading } from "@/components/ui/section-heading";
import type { Lang, Translations } from "@/lib/i18n";
import { cn } from "@/lib/utils";

import { initials, roleDisplay, timeAgo, truncate } from "../model/chat-model";
import { portalChatTime } from "../model/chat-page-state";
import type { Conversation, UserItem } from "../model/types";
import { ChatNewCallButton } from "./chat-new-call-button";

export function ChatSidebar({
  t,
  lang,
  isPatientUser,
  activePeer,
  loading,
  conversationError,
  filteredConvos,
  search,
  onSearchChange,
  showNewChat,
  onToggleNewChat,
  onOpenNewChat,
  userSearch,
  onUserSearchChange,
  usersLoading,
  usersLoaded,
  userError,
  filteredUsers,
  routePeerNotice,
  onRetryUsers,
  onRetryConversations,
  onSelectPeer,
  conferences,
}: {
  conferences?: React.ReactNode;
  t: Translations;
  lang: Lang;
  isPatientUser: boolean;
  activePeer: string | null;
  loading: boolean;
  conversationError: boolean;
  filteredConvos: Conversation[];
  search: string;
  onSearchChange: (value: string) => void;
  showNewChat: boolean;
  onToggleNewChat: () => void;
  onOpenNewChat: () => void;
  userSearch: string;
  onUserSearchChange: (value: string) => void;
  usersLoading: boolean;
  usersLoaded: boolean;
  userError: boolean;
  filteredUsers: UserItem[];
  routePeerNotice: string | null;
  onRetryUsers: () => void;
  onRetryConversations: () => void;
  onSelectPeer: (userId: string, name: string, role: string) => void;
}) {
  return (
    <div
      className={cn(
        "min-h-0 w-full min-w-0 flex-col md:w-80 md:min-w-[280px] md:border-r",
        activePeer ? "hidden md:flex" : "flex",
      )}
    >
      <div className="flex min-h-14 items-center justify-between gap-2 border-b px-3 py-2">
        <h2 className="flex items-center gap-2 text-base font-semibold">
          <SectionHeading icon={MessageSquare}>{t.chat_title}</SectionHeading>
        </h2>
        <div className="flex shrink-0 items-center gap-1">
          <ChatNewCallButton />
          <button
            onClick={onToggleNewChat}
            aria-label={t.chat_new}
            aria-expanded={showNewChat}
            aria-controls="chat-new-peer-picker"
            title={t.chat_new}
            className="flex size-11 items-center justify-center rounded-lg text-foreground transition-colors hover:bg-muted focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring sm:size-9 pointer-coarse:size-11"
          >
            <MessageSquarePlus className="size-[18px]" />
          </button>
        </div>
      </div>

      <div className="px-3 py-2 sm:px-4">
        <div className="relative">
          <Search className="pointer-events-none absolute left-3 top-1/2 size-4 -translate-y-1/2 text-muted-foreground sm:size-3.5" />
          <Input
            placeholder={t.common_search}
            aria-label={t.common_search}
            value={search}
            onChange={(e) => onSearchChange(e.target.value)}
            className="h-11 rounded-lg pl-9 text-base md:h-9 md:text-sm pointer-coarse:h-11 pointer-coarse:text-base"
          />
        </div>
      </div>

      {showNewChat && (
        <div
          id="chat-new-peer-picker"
          data-testid="chat-new-picker"
          className="space-y-2 border-b bg-muted/30 px-3 py-2 animate-in fade-in slide-in-from-top-1 duration-200 sm:px-4"
        >
          <Input
            placeholder={t.chat_search_users}
            aria-label={t.chat_search_users}
            value={userSearch}
            onChange={(e) => onUserSearchChange(e.target.value)}
            className="h-11 rounded-lg text-base md:h-8 md:text-sm pointer-coarse:h-11 pointer-coarse:text-base"
          />
          <div
            className="max-h-[min(14rem,35vh)] space-y-0.5 overflow-y-auto overscroll-y-contain [-webkit-overflow-scrolling:touch] sm:max-h-40"
            role="listbox"
            aria-label={t.chat_search_users}
          >
            {usersLoading || (!usersLoaded && !userError) ? (
              <p role="status" className="py-4 text-center text-xs text-muted-foreground">
                {t.common_loading}
              </p>
            ) : userError ? (
              <div className="flex flex-col items-center gap-2 py-4 text-center">
                <p className="text-xs text-destructive">{t.common_error}</p>
                <Button
                  type="button"
                  variant="outline"
                  size="sm"
                  className="min-h-11 sm:min-h-0 pointer-coarse:min-h-11"
                  onClick={onRetryUsers}
                >
                  {t.common_refresh}
                </Button>
              </div>
            ) : filteredUsers.length === 0 ? (
              <p className="py-4 text-center text-xs text-muted-foreground">
                {t.chat_no_users_found}
              </p>
            ) : (
              filteredUsers.map((u) => (
                <button
                  key={u.id}
                  role="option"
                  aria-selected={activePeer === u.id}
                  onClick={() => onSelectPeer(u.id, u.name, u.role)}
                  className="flex min-h-11 w-full items-center gap-2.5 rounded-lg px-2 py-2 text-left transition-colors hover:bg-muted sm:min-h-0 sm:py-1.5 pointer-coarse:min-h-11 pointer-coarse:py-2"
                >
                  <div className="flex size-8 shrink-0 items-center justify-center rounded-full bg-primary/10 text-xs font-semibold text-primary sm:size-7 sm:text-[10px]">
                    {initials(u.name)}
                  </div>
                  <div className="min-w-0">
                    <p className="truncate text-sm font-medium">{u.name}</p>
                    <p className="text-xs text-muted-foreground sm:text-[10px]">
                      {roleDisplay(u.role, t)}
                    </p>
                  </div>
                </button>
              ))
            )}
          </div>
        </div>
      )}

      {routePeerNotice ? (
        <p
          role="alert"
          data-testid="chat-route-peer-notice"
          className="mx-4 mb-2 rounded-lg border border-destructive/30 bg-destructive/5 px-3 py-2 text-xs text-destructive"
        >
          {routePeerNotice}
        </p>
      ) : null}

      <div className="min-h-0 flex-1 overflow-y-auto overscroll-y-contain [-webkit-overflow-scrolling:touch]">
        {conferences}
        {loading ? (
          <div className="space-y-3 p-4" aria-label={t.common_loading} aria-busy="true">
            {[0, 1, 2, 3].map((item) => (
              <div key={item} className="flex animate-pulse items-center gap-3">
                <div className="size-10 rounded-full bg-muted" />
                <div className="flex-1 space-y-2">
                  <div className="h-3 w-1/2 rounded bg-muted" />
                  <div className="h-2.5 w-4/5 rounded bg-muted" />
                </div>
              </div>
            ))}
          </div>
        ) : conversationError ? (
          <div className="flex flex-col items-center gap-2 px-4 py-8 text-center">
            <p className="text-sm text-destructive">{t.chat_load_failed}</p>
            <Button
              type="button"
              variant="outline"
              size="sm"
              className="min-h-10 sm:min-h-0"
              onClick={onRetryConversations}
            >
              {t.common_refresh}
            </Button>
          </div>
        ) : filteredConvos.length === 0 ? (
          <div className="hidden flex-col items-center gap-3 px-5 py-10 text-center only:flex">
            <p className="text-sm text-muted-foreground">{t.chat_no_conversations}</p>
            <Button
              type="button"
              size="sm"
              className="min-h-11 sm:min-h-0"
              onClick={onOpenNewChat}
            >
              <MessageSquarePlus className="size-4" />
              {t.chat_start_conversation}
            </Button>
          </div>
        ) : (
          filteredConvos.map((c) => (
            <button
              key={c.user_id}
              aria-current={activePeer === c.user_id ? "page" : undefined}
              onClick={() => onSelectPeer(c.user_id, c.name, c.role)}
              className={cn(
                "flex min-h-[64px] w-full items-center gap-3 border-b border-border/30 px-3.5 py-3 text-left transition-colors sm:px-5",
                activePeer === c.user_id ? "bg-primary/5" : "hover:bg-muted/50",
              )}
            >
              <div className="flex size-10 shrink-0 items-center justify-center rounded-full bg-primary/10 text-xs font-semibold text-primary">
                {initials(c.name)}
              </div>
              <div className="min-w-0 flex-1">
                <div className="flex items-center justify-between gap-2">
                  <span className="truncate text-sm font-medium">{c.name}</span>
                  <span className="shrink-0 font-mono text-xs tabular-nums text-muted-foreground sm:text-[10px]">
                    {isPatientUser ? portalChatTime(c.last_at) : timeAgo(c.last_at, lang)}
                  </span>
                </div>
                <div className="mt-0.5 flex items-center justify-between gap-2">
                  <span
                    className={cn(
                      "truncate text-xs",
                      c.unread > 0 ? "font-medium text-foreground" : "text-muted-foreground",
                    )}
                  >
                    {c.is_mine ? `${t.chat_you}: ` : ""}
                    {truncate(c.last_message, 40)}
                  </span>
                  {c.unread > 0 && (
                    <span className="flex h-[20px] min-w-[20px] shrink-0 items-center justify-center rounded-full bg-primary px-1.5 text-[11px] font-semibold text-primary-foreground sm:h-[18px] sm:min-w-[18px] sm:px-1 sm:text-[10px]">
                      {c.unread}
                    </span>
                  )}
                </div>
              </div>
            </button>
          ))
        )}
      </div>
    </div>
  );
}
