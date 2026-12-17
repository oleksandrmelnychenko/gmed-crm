import { useRef, useState } from "react";
import { ConferenceChat, ConferenceList, type ConferenceDrafts } from "@/components/video-call/conference-chat";
import { MessageSquare, Paperclip } from "lucide-react";

import { DirtyDismissConfirmDialog } from "@/components/ui/dirty-dismiss-confirm-dialog";
import { cn } from "@/lib/utils";
import { usePortalPatientId } from "@/lib/portal-patient-context";
import { usePortalLang } from "@/lib/portal-i18n";

import { useChatWorkspace } from "./model/use-chat-workspace";
import { ChatComposer } from "./ui/chat-composer";
import { ChatMessageList } from "./ui/chat-message-list";
import { ChatSidebar } from "./ui/chat-sidebar";
import { ChatThreadHeader } from "./ui/chat-thread-header";

export function ChatPage() {
  const [conferenceDrafts] = useState<ConferenceDrafts>(() => new Map());
  const workspaceRef = useRef<HTMLDivElement>(null);
  const messagesScrollRef = useRef<HTMLDivElement>(null);
  const messagesEndRef = useRef<HTMLDivElement>(null);
  const fileInputRef = useRef<HTMLInputElement>(null);
  const composerRef = useRef<HTMLTextAreaElement>(null);
  const messageSearchInputRef = useRef<HTMLInputElement>(null);

  const chat = useChatWorkspace({
    workspaceRef,
    messagesScrollRef,
    composerRef,
    messageSearchInputRef,
  });

  const portalPatient = usePortalPatientId(chat.myId);
  const { portalLang } = usePortalLang();
  const groupLang = chat.isPatientUser ? portalLang : chat.lang;

  if (!chat.canViewChat) {
    return (
      <div className="rounded-2xl border bg-card p-8 text-sm text-muted-foreground shadow-sm">
        {chat.t.chat_access_denied}
      </div>
    );
  }

  return (
    <div
      ref={workspaceRef}
      style={chat.phoneWorkspaceHeight ? { height: chat.phoneWorkspaceHeight } : undefined}
      className={cn(
        "flex overflow-hidden rounded-xl border bg-card shadow-sm sm:rounded-2xl",
        chat.phoneWorkspaceHeight
          ? "min-h-0"
          : "h-[calc(var(--vvh,100dvh)-5.5rem-var(--safe-area-top)-var(--safe-area-bottom))] min-h-[240px] sm:h-[calc(var(--vvh,100dvh)-8rem)] sm:min-h-[320px]",
      )}
      data-testid="chat-workspace"
    >
      <ChatSidebar
        t={chat.t}
        lang={chat.lang}
        isPatientUser={chat.isPatientUser}
        activePeer={chat.conferenceId || chat.activePeer}
        conferences={chat.conferencesEnabled ? (
          <ConferenceList key={[chat.myId, portalPatient].join("/")} myId={chat.myId} lang={groupLang} search={chat.search}
            activeId={chat.conferenceId} onOpen={chat.openConference} />
        ) : null}
        loading={chat.loading}
        conversationError={chat.conversationError}
        filteredConvos={chat.filteredConvos}
        search={chat.search}
        onSearchChange={chat.setSearch}
        showNewChat={chat.showNewChat}
        onToggleNewChat={() => chat.setShowNewChat(!chat.showNewChat)}
        onOpenNewChat={() => chat.setShowNewChat(true)}
        userSearch={chat.userSearch}
        onUserSearchChange={chat.setUserSearch}
        usersLoading={chat.usersLoading}
        usersLoaded={chat.usersLoaded}
        userError={chat.userError}
        filteredUsers={chat.filteredUsers}
        routePeerNotice={chat.routePeerNotice}
        onRetryUsers={() => void chat.loadUsers()}
        onRetryConversations={() => void chat.loadConversations()}
        onSelectPeer={chat.openConversation}
      />

      <div
        onDragOver={chat.handlePanelDragOver}
        onDragLeave={chat.handlePanelDragLeave}
        onDrop={chat.handlePanelDrop}
        data-testid="chat-message-panel"
        className={cn(
          "relative min-h-0 min-w-0 flex-1 flex-col",
          chat.conferenceId || chat.activePeer ? "flex" : "hidden md:flex",
        )}
      >
        {chat.draggingFiles && chat.activePeer ? (
          <div className="pointer-events-none absolute inset-2 z-30 flex items-center justify-center rounded-xl border-2 border-dashed border-primary bg-background/95 p-6 text-center font-medium">
            <Paperclip className="mr-2 size-5" />
            {chat.t.chat_attachments_drop}
          </div>
        ) : null}

        {chat.conferenceId ? (
          <ConferenceChat id={chat.conferenceId} myId={chat.myId} lang={groupLang}
            drafts={conferenceDrafts} onClose={chat.closeConversation} />
        ) : !chat.activePeer ? (
          <div className="flex flex-1 flex-col items-center justify-center gap-3 text-muted-foreground">
            <MessageSquare className="size-12 opacity-30" />
            <p className="text-sm">{chat.t.chat_select_conversation}</p>
          </div>
        ) : (
          <>
            <ChatThreadHeader
              t={chat.t}
              activePeer={chat.activePeer}
              activeName={chat.activeName}
              activeRole={chat.activeRole}
              effectivePatientId={chat.effectivePatientId}
              connectionStatus={chat.connectionStatus}
              mobileSearchOpen={chat.mobileSearchOpen}
              messageSearch={chat.messageSearch}
              messageSearchInputRef={messageSearchInputRef}
              onCloseConversation={chat.closeConversation}
              onToggleMobileSearch={chat.handleToggleMobileSearch}
              onMessageSearchChange={chat.setMessageSearch}
              onVideoCallPatientRequired={chat.handleVideoCallPatientRequired}
            />

            <ChatMessageList
              t={chat.t}
              lang={chat.lang}
              myId={chat.myId}
              isPatientUser={chat.isPatientUser}
              messagesScrollRef={messagesScrollRef}
              messagesEndRef={messagesEndRef}
              messagesCount={chat.messages.length}
              displayMsgs={chat.displayMsgs}
              messageLoading={chat.messageLoading}
              messageError={chat.messageError}
              messageSearch={chat.messageSearch}
              hasOlderMessages={chat.hasOlderMessages}
              olderMessagesLoading={chat.olderMessagesLoading}
              showScrollToLatest={chat.showScrollToLatest}
              expiryClock={chat.expiryClock}
              sending={chat.sending}
              deletingMessageId={chat.deletingMessageId}
              hasMultipleSharedPatients={chat.hasMultipleSharedPatients}
              sharedPatientById={chat.sharedPatientById}
              loadAttachmentBlob={chat.loadAttachmentBlob}
              onScroll={chat.handleMessagesScroll}
              onRetryMessages={() =>
                chat.activePeer && void chat.loadMessagesForPeer(chat.activePeer, true).catch(() => undefined)
              }
              onLoadOlder={() => void chat.loadOlderMessages()}
              onRetryTextMessage={(message) => void chat.retryTextMessage(message)}
              onRequestDelete={chat.setDeleteTarget}
              onScrollToLatest={chat.handleScrollToLatest}
            />

            <ChatComposer
              t={chat.t}
              lang={chat.lang}
              activePeer={chat.activePeer}
              fileInputRef={fileInputRef}
              composerRef={composerRef}
              composerNeedsSafeArea={chat.composerNeedsSafeArea}
              input={chat.input}
              onInputChange={chat.setInput}
              sending={chat.sending}
              pendingFiles={chat.pendingFiles}
              attachmentUpload={chat.attachmentUpload}
              secureStatus={chat.secureStatus}
              onClearSecureStatus={() => chat.setSecureStatus(null)}
              messageTimerSeconds={chat.messageTimerSeconds}
              messageTimerLabel={chat.messageTimerLabel}
              onMessageTimerChange={chat.setMessageTimerSeconds}
              hasMultipleSharedPatients={chat.hasMultipleSharedPatients}
              activeSharedPatients={chat.activeSharedPatients}
              selectedPatientId={chat.selectedPatientId}
              needsPatientSelection={chat.needsPatientSelection}
              onSelectPatient={chat.handleSelectPatient}
              onAddPendingFiles={chat.addPendingFiles}
              onRemovePendingFile={chat.removePendingFile}
              onSubmit={(event) => void chat.handleSend(event)}
            />

            <DirtyDismissConfirmDialog
              open={chat.deleteTarget !== null}
              title={chat.t.chat_message_delete_title}
              message={chat.t.chat_message_delete_description}
              cancelLabel={chat.t.common_cancel}
              confirmLabel={chat.t.common_delete}
              destructive
              confirmDisabled={chat.deletingMessageId !== null}
              onCancel={() => chat.setDeleteTarget(null)}
              onConfirm={() => void chat.confirmDeleteMessage()}
            />
          </>
        )}
      </div>
    </div>
  );
}
