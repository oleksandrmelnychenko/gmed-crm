import {
  useCallback,
  useEffect,
  useLayoutEffect,
  useReducer,
  useRef,
  useState,
  type DragEvent,
  type RefObject,
  type SetStateAction,
  type UIEvent,
} from "react";
import { useLocation, useSearchParams } from "react-router-dom";

import { deNormalize } from "@/components/data-table/search";
import { useAuth } from "@/lib/auth";
import { chatE2EPreviewText } from "@/lib/chat-e2e";
import { useLang } from "@/lib/i18n";

import {
  fetchAllowedPeer,
  fetchAllowedPeers,
  fetchConversations,
  fetchLatestPeerMessage,
  fetchPeerMessages,
  markPeerMessagesRead,
} from "../data/chat-api";
import type { PendingChatAttachment } from "./attachments";
import {
  canAccessChat,
  canMarkLoadedMessagesRead,
  mergeChatMessages,
  reconcileChatMessages,
  roleDisplay,
  sortChatMessages,
} from "./chat-model";
import {
  chatPageReducer,
  createChatPageFieldPatch,
  createInitialChatPageState,
  formatMessageTimerLabel,
  type ChatConnectionStatus,
  type ChatDraft,
  type ChatPageState,
  type RoutePeerLookup,
} from "./chat-page-state";
import type { ChatSharedPatient, Conversation, Message, UserItem } from "./types";
import { useChatDelivery } from "./use-chat-delivery";
import { useChatE2E } from "./use-chat-e2e";
import { useChatSocket } from "./use-chat-socket";
import { useChatViewportFit } from "./use-chat-viewport-fit";

export type ChatWorkspaceDomRefs = {
  workspaceRef: RefObject<HTMLDivElement | null>;
  messagesScrollRef: RefObject<HTMLDivElement | null>;
  composerRef: RefObject<HTMLTextAreaElement | null>;
  messageSearchInputRef: RefObject<HTMLInputElement | null>;
};

function matchesNormalizedQuery(value: string, normalizedQuery: string): boolean {
  return deNormalize(value).includes(normalizedQuery);
}

export function useChatWorkspace({
  workspaceRef,
  messagesScrollRef,
  composerRef,
  messageSearchInputRef,
}: ChatWorkspaceDomRefs) {
  const { user } = useAuth();
  const { t, lang } = useLang();
  const location = useLocation();
  const [searchParams, setSearchParams] = useSearchParams();
  const myId = user?.id ?? "";
  const canViewChat = canAccessChat(user?.role);
  const conferencesEnabled = Boolean(user?.video_calls_enabled);
  const conferenceId = conferencesEnabled && !searchParams.has("peer") ? searchParams.get("conference") : null;

  const [chatState, dispatchChatState] = useReducer(
    chatPageReducer,
    undefined,
    createInitialChatPageState,
  );
  const {
    conversations,
    messages,
    activePeer,
    activeName,
    activeRole,
    input,
    loading,
    messageLoading,
    olderMessagesLoading,
    hasOlderMessages,
    connectionStatus,
    sending,
    conversationError,
    messageError,
    userError,
    search,
    messageSearch,
    showNewChat,
    allUsers,
    userSearch,
    pendingFiles,
    secureStatus,
    messageTimerSeconds,
    deleteTarget,
    deletingMessageId,
    expiryClock,
    usersLoading,
    showScrollToLatest,
  } = chatState;

  const setChatField = <K extends keyof ChatPageState>(
    field: K,
    value: SetStateAction<ChatPageState[K]>,
  ) => dispatchChatState(createChatPageFieldPatch(field, value));
  const setConversations = (value: SetStateAction<Conversation[]>) =>
    setChatField("conversations", value);
  const setMessages = (value: SetStateAction<Message[]>) =>
    setChatField("messages", value);
  const setActivePeer = (value: SetStateAction<string | null>) =>
    setChatField("activePeer", value);
  const setActiveName = (value: SetStateAction<string>) =>
    setChatField("activeName", value);
  const setActiveRole = (value: SetStateAction<string>) =>
    setChatField("activeRole", value);
  const setInput = (value: SetStateAction<string>) =>
    setChatField("input", value);
  const setLoading = (value: SetStateAction<boolean>) =>
    setChatField("loading", value);
  const setMessageLoading = (value: SetStateAction<boolean>) =>
    setChatField("messageLoading", value);
  const setOlderMessagesLoading = (value: SetStateAction<boolean>) =>
    setChatField("olderMessagesLoading", value);
  const setHasOlderMessages = (value: SetStateAction<boolean>) =>
    setChatField("hasOlderMessages", value);
  const setConnectionStatus = (value: SetStateAction<ChatConnectionStatus>) =>
    setChatField("connectionStatus", value);
  const setSending = (value: SetStateAction<boolean>) =>
    setChatField("sending", value);
  const setConversationError = (value: SetStateAction<boolean>) =>
    setChatField("conversationError", value);
  const setMessageError = (value: SetStateAction<boolean>) =>
    setChatField("messageError", value);
  const setUserError = (value: SetStateAction<boolean>) =>
    setChatField("userError", value);
  const setSearch = (value: SetStateAction<string>) =>
    setChatField("search", value);
  const setMessageSearch = (value: SetStateAction<string>) =>
    setChatField("messageSearch", value);
  const setShowNewChat = (value: SetStateAction<boolean>) =>
    setChatField("showNewChat", value);
  const setAllUsers = (value: SetStateAction<UserItem[]>) =>
    setChatField("allUsers", value);
  const setUserSearch = (value: SetStateAction<string>) =>
    setChatField("userSearch", value);
  const setPendingFiles = (value: SetStateAction<PendingChatAttachment[]>) =>
    setChatField("pendingFiles", value);
  const setSecureStatus = (value: SetStateAction<string | null>) =>
    setChatField("secureStatus", value);
  const setMessageTimerSeconds = (value: SetStateAction<number>) =>
    setChatField("messageTimerSeconds", value);
  const setDeleteTarget = (value: SetStateAction<Message | null>) =>
    setChatField("deleteTarget", value);
  const setDeletingMessageId = (value: SetStateAction<string | null>) =>
    setChatField("deletingMessageId", value);

  const activePeerRef = useRef<string | null>(null);
  const ignoredRoutePeerRef = useRef<string | null>(null);
  const messageRequestIdRef = useRef(0);
  const conversationRequestIdRef = useRef(0);
  const userRequestIdRef = useRef(0);
  const scrollToBottomRef = useRef(true);
  const scrollContentRef = useRef<{ newestId?: string; fileCount: number } | null>(null);
  const prependScrollRef = useRef<{ height: number; top: number } | null>(null);
  const outboxRef = useRef(new Map<string, Message>());
  const draftRef = useRef(new Map<string, ChatDraft>());
  const [selectedPatientId, setSelectedPatientId] = useState("");
  const patientAutoDefaultPeerRef = useRef<string | null>(null);
  const [draggingFiles, setDraggingFiles] = useState(false);
  const routePeerHintRef = useRef<{ peer: string; name: string; role: string } | null>(null);
  const routePeerRequestsRef = useRef(new Set<string>());
  const [routePeers, setRoutePeers] = useState<Record<string, RoutePeerLookup>>({});
  const [usersLoaded, setUsersLoaded] = useState(false);
  const [mobileSearchOpen, setMobileSearchOpen] = useState(false);

  const { phoneWorkspaceHeight, composerNeedsSafeArea } = useChatViewportFit({
    workspaceRef,
    activePeer,
  });

  const { setAfterRescue, hydrateMessages, loadAttachmentBlob } = useChatE2E({
    myId,
    lang,
    t,
  });

  useLayoutEffect(() => {
    const container = messagesScrollRef.current;
    if (!container) return;
    const newest = sortChatMessages(messages)[0];
    const newestId = newest?.client_message_id || newest?.id;
    const previous = scrollContentRef.current;
    const contentChanged =
      !previous ||
      previous.newestId !== newestId ||
      previous.fileCount !== pendingFiles.length;
    scrollContentRef.current = { newestId, fileCount: pendingFiles.length };
    const prepend = prependScrollRef.current;
    if (prepend) {
      container.scrollTop = prepend.top + container.scrollHeight - prepend.height;
      prependScrollRef.current = null;
    } else if (scrollToBottomRef.current && contentChanged) {
      container.scrollTop = container.scrollHeight;
    }
    dispatchChatState({
      showScrollToLatest: container.scrollHeight - container.scrollTop - container.clientHeight > 100,
    });
  }, [messages, pendingFiles.length]);

  useEffect(() => {
    const composer = composerRef.current;
    if (!composer) return;
    composer.style.height = "auto";
    composer.style.height = `${Math.min(composer.scrollHeight, 112)}px`;
  }, [input]);

  useEffect(() => {
    if (!scrollToBottomRef.current) return;
    const container = messagesScrollRef.current;
    if (container) container.scrollTop = container.scrollHeight;
  }, [phoneWorkspaceHeight]);

  useEffect(() => {
    if (!messages.some((message) => message.expires_at)) return;
    dispatchChatState({ expiryClock: Date.now() });
    const interval = window.setInterval(() => {
      dispatchChatState({ expiryClock: Date.now() });
    }, 1_000);
    return () => window.clearInterval(interval);
  }, [messages]);

  const conversationPreviewsRef = useRef(
    new Map<string, { source: string; text: string; decrypted: boolean }>(),
  );
  const previewRequestsRef = useRef(new Map<string, Promise<string>>());

  const loadConversations = useCallback(async () => {
    if (!canViewChat) {
      setConversations([]);
      setLoading(false);
      return;
    }
    const requestId = ++conversationRequestIdRef.current;
    try {
      const data = await fetchConversations();
      if (requestId !== conversationRequestIdRef.current) return;
      const previewSource = (conversation: Conversation) =>
        JSON.stringify([
          myId,
          conversation.user_id,
          conversation.last_at,
          conversation.is_mine,
          conversation.last_message,
        ]);
      const encryptedPreview = chatE2EPreviewText(lang);
      setConversations(
        data.map((conversation) => {
          if (!conversation.is_e2e) return conversation;
          const cached = conversationPreviewsRef.current.get(conversation.user_id);
          return {
            ...conversation,
            last_message:
              cached?.source === previewSource(conversation) ? cached.text : encryptedPreview,
          };
        }),
      );
      setConversationError(false);
      setLoading(false);
      const peers = new Set(data.map((conversation) => conversation.user_id));
      for (const peer of conversationPreviewsRef.current.keys()) {
        if (!peers.has(peer)) conversationPreviewsRef.current.delete(peer);
      }
      void Promise.all(
        data
          .filter((conversation) => conversation.is_e2e)
          .map(async (conversation) => {
            const source = previewSource(conversation);
            const cached = conversationPreviewsRef.current.get(conversation.user_id);
            if (cached?.source === source && cached.decrypted) return;
            let pending = previewRequestsRef.current.get(source);
            if (!pending) {
              pending = (async () => {
                const latest = await fetchLatestPeerMessage(conversation.user_id);
                if (
                  !latest ||
                  Date.parse(latest.created_at) !== Date.parse(conversation.last_at) ||
                  (latest.from_user === myId) !== conversation.is_mine
                ) {
                  return encryptedPreview;
                }
                const [hydrated] = await hydrateMessages(conversation.user_id, [latest]);
                const preview = hydrated.message || hydrated.attachment_filename || "";
                conversationPreviewsRef.current.set(conversation.user_id, {
                  source,
                  text: preview,
                  decrypted: !hydrated.decryption_failed,
                });
                return preview;
              })();
              previewRequestsRef.current.set(source, pending);
            }
            try {
              const preview = await pending;
              if (requestId !== conversationRequestIdRef.current) return;
              setConversations((current) =>
                current.map((row) =>
                  row.user_id === conversation.user_id ? { ...row, last_message: preview } : row,
                ),
              );
            } catch {
              // Ignore failed preview lookup.
            } finally {
              previewRequestsRef.current.delete(source);
            }
          }),
      );
    } catch {
      if (requestId === conversationRequestIdRef.current) setConversationError(true);
    } finally {
      if (requestId === conversationRequestIdRef.current) setLoading(false);
    }
  }, [canViewChat, hydrateMessages, lang, myId]);

  const loadMessagesForPeer = useCallback(
    async (peerId: string, markRead = false, preserveHistory = true) => {
      if (!canViewChat) {
        setMessages([]);
        return;
      }
      const requestId = ++messageRequestIdRef.current;
      if (!preserveHistory) setMessageLoading(true);
      try {
        const msgs = await fetchPeerMessages(peerId);
        const hydrated = await hydrateMessages(peerId, msgs);
        if (requestId !== messageRequestIdRef.current || activePeerRef.current !== peerId) {
          return;
        }
        setMessageError(false);
        for (const message of hydrated) {
          if (message.client_message_id) outboxRef.current.delete(message.client_message_id);
        }
        setMessages((current) => {
          const pending = [...outboxRef.current.values()].filter(
            (message) => message.to_user === peerId,
          );
          return reconcileChatMessages(
            mergeChatMessages(preserveHistory ? current : [], pending),
            hydrated,
          );
        });
        setHasOlderMessages((current) =>
          preserveHistory ? current || msgs.length === 100 : msgs.length === 100,
        );
        if (
          markRead &&
          document.visibilityState === "visible" &&
          canMarkLoadedMessagesRead(hydrated, myId)
        ) {
          await markPeerMessagesRead(peerId)
            .then(() => {
              conversationRequestIdRef.current++;
              setConversations((current) =>
                current.map((conversation) =>
                  conversation.user_id === peerId ? { ...conversation, unread: 0 } : conversation,
                ),
              );
              return loadConversations();
            })
            .catch(() => undefined);
        }
      } catch (error) {
        if (requestId === messageRequestIdRef.current && activePeerRef.current === peerId) {
          setMessageError(true);
        }
        throw error;
      } finally {
        if (requestId === messageRequestIdRef.current && activePeerRef.current === peerId) {
          setMessageLoading(false);
        }
      }
    },
    [canViewChat, hydrateMessages, loadConversations, myId],
  );

  const loadOlderMessages = useCallback(async () => {
    if (!activePeer || olderMessagesLoading || !hasOlderMessages) return;
    const oldest = sortChatMessages(
      messages.filter((message) => !message.id.startsWith("local-")),
    ).at(-1);
    if (!oldest || oldest.id.startsWith("local-")) return;

    setOlderMessagesLoading(true);
    try {
      const raw = await fetchPeerMessages(activePeer, oldest);
      const hydrated = await hydrateMessages(activePeer, raw);
      if (activePeerRef.current !== activePeer) return;
      const container = messagesScrollRef.current;
      if (container) {
        prependScrollRef.current = {
          height: container.scrollHeight,
          top: container.scrollTop,
        };
      }
      setMessages((current) => mergeChatMessages(current, hydrated));
      setHasOlderMessages(raw.length === 100);
    } catch {
      setMessageError(true);
    } finally {
      if (activePeerRef.current === activePeer) setOlderMessagesLoading(false);
    }
  }, [activePeer, hasOlderMessages, hydrateMessages, messages, olderMessagesLoading]);

  useEffect(() => {
    void loadConversations();
  }, [canViewChat, loadConversations]);

  useEffect(() => {
    activePeerRef.current = activePeer;
  }, [activePeer]);

  useEffect(() => {
    setAfterRescue((job) => {
      if (job.kind === "attachment" && activePeerRef.current === job.peerId) {
        void loadMessagesForPeer(job.peerId).catch(() => undefined);
      }
    });
  }, [setAfterRescue, loadMessagesForPeer]);

  useChatSocket({
    canViewChat,
    myId,
    activePeerRef,
    loadConversations,
    loadMessagesForPeer,
    setConnectionStatus,
    setMessages,
  });

  function clearActiveConversation() {
    if (activePeer) {
      draftRef.current.set(activePeer, {
        input,
        pendingFiles,
        messageTimerSeconds,
        selectedPatientId,
      });
    }
    setInput("");
    setMessageTimerSeconds(0);
    setSelectedPatientId("");
    patientAutoDefaultPeerRef.current = null;
    messageRequestIdRef.current += 1;
    activePeerRef.current = null;
    setActivePeer(null);
    setActiveName("");
    setActiveRole("");
    setMessages([]);
    setHasOlderMessages(false);
    setMessageLoading(false);
    setMessageError(false);
    setPendingFiles([]);
    setMessageSearch("");
    setMobileSearchOpen(false);
    setSecureStatus(null);
  }

  const openPeerFromRoute = useCallback((peer: string, name: string, role: string) => {
    scrollToBottomRef.current = true;
    scrollContentRef.current = null;
    prependScrollRef.current = null;
    messageRequestIdRef.current += 1;
    activePeerRef.current = peer;
    patientAutoDefaultPeerRef.current = null;
    const savedDraft = draftRef.current.get(peer);
    setSelectedPatientId(savedDraft?.selectedPatientId ?? "");
    setActivePeer(peer);
    setActiveName(name);
    setActiveRole(role);
    setMessages([...outboxRef.current.values()].filter((message) => message.to_user === peer));
    setHasOlderMessages(false);
    setMessageLoading(true);
    setMessageError(false);
    setShowNewChat(false);
    dispatchChatState({
      ...(savedDraft
        ? {
            input: savedDraft.input,
            pendingFiles: savedDraft.pendingFiles,
            messageTimerSeconds: savedDraft.messageTimerSeconds,
          }
        : { input: "", pendingFiles: [], messageTimerSeconds: 0 }),
      olderMessagesLoading: false,
      deleteTarget: null,
      showScrollToLatest: false,
      secureStatus: null,
    });
    setMessageSearch("");
    setMobileSearchOpen(false);
  }, []);

  useEffect(() => {
    const peer = searchParams.get("peer");
    if (!peer) {
      ignoredRoutePeerRef.current = null;
      return;
    }
    const hintName = searchParams.get("name")?.trim() ?? "";
    const hintRole = searchParams.get("role")?.trim() ?? "";
    if (hintName || hintRole) {
      routePeerHintRef.current = {
        peer,
        name: hintName.slice(0, 200),
        role: hintRole.slice(0, 64),
      };
    }
    if (ignoredRoutePeerRef.current === peer) return;

    const fromConversation = conversations.find((item) => item.user_id === peer);
    const fromUserList = allUsers.find((item) => item.id === peer);
    const lookup = routePeers[peer];
    const fromServer = typeof lookup === "object" ? lookup : undefined;
    if (lookup === "refused" && !fromConversation && !fromUserList) {
      if (activePeer === peer) clearActiveConversation();
      return;
    }
    const hint = routePeerHintRef.current?.peer === peer ? routePeerHintRef.current : null;
    const current = activePeer === peer ? { name: activeName, role: activeRole } : null;
    const name =
      fromConversation?.name ||
      fromUserList?.name ||
      fromServer?.name ||
      current?.name ||
      hint?.name ||
      "";
    const role =
      fromConversation?.role ||
      fromUserList?.role ||
      fromServer?.role ||
      current?.role ||
      hint?.role ||
      "";

    if (activePeer !== peer && name) {
      if (activePeer) {
        draftRef.current.set(activePeer, {
          input,
          pendingFiles,
          messageTimerSeconds,
          selectedPatientId,
        });
      }
      openPeerFromRoute(peer, name, role);
    } else if (activePeer === peer && name && (name !== activeName || role !== activeRole)) {
      setActiveName(name);
      setActiveRole(role);
    }
  }, [
    activeName,
    activePeer,
    activeRole,
    allUsers,
    conversations,
    openPeerFromRoute,
    routePeers,
    searchParams,
  ]);

  useEffect(() => {
    const peer = searchParams.get("peer");
    if (!peer || !canViewChat || loading || peer === myId) return;
    if (
      conversations.some((item) => item.user_id === peer) ||
      allUsers.some((item) => item.id === peer)
    ) {
      return;
    }
    if (routePeerRequestsRef.current.has(peer)) return;
    routePeerRequestsRef.current.add(peer);
    void fetchAllowedPeer(peer)
      .then((found) => setRoutePeers((current) => ({ ...current, [peer]: found ?? "refused" })))
      .catch(() => setRoutePeers((current) => ({ ...current, [peer]: "failed" })));
  }, [allUsers, canViewChat, conversations, loading, myId, searchParams]);

  const routePeerId = searchParams.get("peer");
  const routePeerLookup = routePeerId ? routePeers[routePeerId] : undefined;
  const routePeerNotice =
    routePeerId && routePeerId !== activePeer
      ? routePeerLookup === "refused" && !conversations.some((item) => item.user_id === routePeerId)
        ? t.chat_peer_unavailable
        : routePeerLookup === "failed"
          ? t.chat_load_failed
          : null
      : null;

  useEffect(() => {
    const state = location.state as {
      __gmedNavigationUserId?: unknown;
      chatDraft?: unknown;
      chatDraftPeerId?: unknown;
    } | null;
    if (!state) return;

    const peer = searchParams.get("peer");
    const isOwnedDraft =
      state.__gmedNavigationUserId === myId &&
      state.chatDraftPeerId === peer &&
      typeof state.chatDraft === "string" &&
      state.chatDraft.length <= 10_000;
    if (isOwnedDraft) {
      setInput(state.chatDraft as string);
    }

    setSearchParams((current) => new URLSearchParams(current), { replace: true, state: null });
  }, [location.state, myId, searchParams, setSearchParams]);

  useEffect(() => {
    if (!searchParams.has("draft") && !searchParams.has("name") && !searchParams.has("role")) return;
    setSearchParams(
      (current) => {
        const next = new URLSearchParams(current);
        next.delete("draft");
        next.delete("name");
        next.delete("role");
        return next;
      },
      { replace: true },
    );
  }, [searchParams, setSearchParams]);

  useEffect(() => {
    if (!activePeer) {
      setMessages([]);
      setHasOlderMessages(false);
      return;
    }
    void (async () => {
      try {
        await loadMessagesForPeer(activePeer, true, false);
        void loadConversations();
      } catch {
        // Handled in loadMessagesForPeer.
      }
    })();
  }, [activePeer, loadConversations, loadMessagesForPeer]);

  const openConversation = (userId: string, name: string, role: string) => {
    if (userId === activePeerRef.current) {
      void loadMessagesForPeer(userId, true).catch(() => undefined);
      return;
    }
    if (activePeer) {
      draftRef.current.set(activePeer, {
        input,
        pendingFiles,
        messageTimerSeconds,
        selectedPatientId,
      });
    }
    ignoredRoutePeerRef.current = null;
    openPeerFromRoute(userId, name, role);
    setSearchParams(
      (current) => {
        const next = new URLSearchParams(current);
        next.delete("conference");
        next.set("peer", userId);
        next.delete("name");
        next.delete("role");
        next.delete("draft");
        return next;
      },
      { replace: true },
    );
  };

  const openConference = (callId: string) => {
    ignoredRoutePeerRef.current = activePeerRef.current;
    clearActiveConversation();
    setShowNewChat(false);
    setSearchParams({ conference: callId }, { replace: true });
  };

  const closeConversation = () => {
    ignoredRoutePeerRef.current = activePeerRef.current;
    clearActiveConversation();
    setSearchParams(
      (current) => {
        const next = new URLSearchParams(current);
        next.delete("conference");
        next.delete("peer");
        next.delete("name");
        next.delete("role");
        next.delete("draft");
        return next;
      },
      { replace: true },
    );
  };

  const loadUsers = useCallback(async () => {
    if (!canViewChat) {
      setAllUsers([]);
      return;
    }
    setUserError(false);
    const requestId = ++userRequestIdRef.current;
    dispatchChatState({ usersLoading: true });
    try {
      const data = await fetchAllowedPeers("");
      if (requestId !== userRequestIdRef.current) return;
      setAllUsers(data);
    } catch {
      if (requestId === userRequestIdRef.current) setUserError(true);
    } finally {
      if (requestId === userRequestIdRef.current) {
        dispatchChatState({ usersLoading: false });
        setUsersLoaded(true);
      }
    }
  }, [canViewChat]);

  useEffect(() => {
    if (!showNewChat) return;
    const timer = window.setTimeout(() => void loadUsers(), 250);
    return () => window.clearTimeout(timer);
  }, [loadUsers, showNewChat]);

  const activeSharedPatients: ChatSharedPatient[] = (() => {
    if (!activePeer || user?.role === "patient") return [];
    const fromConversation = conversations.find(
      (item) => item.user_id === activePeer,
    )?.shared_patients;
    if (fromConversation && fromConversation.length > 0) return fromConversation;
    const fromUserList = allUsers.find((item) => item.id === activePeer)?.shared_patients;
    if (fromUserList && fromUserList.length > 0) return fromUserList;
    const lookup = routePeers[activePeer];
    if (
      lookup &&
      typeof lookup === "object" &&
      lookup.shared_patients &&
      lookup.shared_patients.length > 0
    ) {
      return lookup.shared_patients;
    }
    return [];
  })();
  const hasMultipleSharedPatients = activeSharedPatients.length > 1;
  const sharedPatientById = new Map(activeSharedPatients.map((patient) => [patient.id, patient]));
  const needsPatientSelection = hasMultipleSharedPatients && !selectedPatientId;
  const effectivePatientId = hasMultipleSharedPatients ? selectedPatientId || undefined : undefined;

  useEffect(() => {
    if (!activePeer || !hasMultipleSharedPatients) return;
    if (selectedPatientId && !activeSharedPatients.some((patient) => patient.id === selectedPatientId)) {
      setSelectedPatientId("");
      return;
    }
    if (selectedPatientId || patientAutoDefaultPeerRef.current === activePeer) return;
    const latestFromPeer = sortChatMessages(messages).find(
      (message) =>
        message.from_user === activePeer &&
        Boolean(message.patient_id) &&
        activeSharedPatients.some((patient) => patient.id === message.patient_id),
    );
    if (latestFromPeer?.patient_id) {
      patientAutoDefaultPeerRef.current = activePeer;
      setSelectedPatientId(latestFromPeer.patient_id);
    }
  }, [activePeer, activeSharedPatients, hasMultipleSharedPatients, messages, selectedPatientId]);

  const handleSelectPatient = (nextPatientId: string) => {
    patientAutoDefaultPeerRef.current = activePeer;
    setSelectedPatientId(nextPatientId);
  };

  const {
    attachmentUpload,
    canAcceptFiles,
    addPendingFiles,
    removePendingFile,
    handleSend,
    retryTextMessage,
    confirmDeleteMessage,
  } = useChatDelivery({
    t,
    myId,
    activePeer,
    input,
    pendingFiles,
    messageTimerSeconds,
    deleteTarget,
    deletingMessageId,
    needsPatientSelection,
    effectivePatientId,
    activePeerRef,
    messageRequestIdRef,
    scrollToBottomRef,
    outboxRef,
    draftRef,
    dispatchChatState,
    setInput,
    setMessages,
    setPendingFiles,
    setMessageTimerSeconds,
    setSecureStatus,
    setSending,
    setDeleteTarget,
    setDeletingMessageId,
    hydrateMessages,
    loadConversations,
    loadMessagesForPeer,
  });

  const handlePanelDragOver = (event: DragEvent<HTMLDivElement>) => {
    if (!event.dataTransfer.types.includes("Files")) return;
    event.preventDefault();
    const allowed = canAcceptFiles();
    event.dataTransfer.dropEffect = allowed ? "copy" : "none";
    if (allowed) setDraggingFiles(true);
  };

  const handlePanelDragLeave = (event: DragEvent<HTMLDivElement>) => {
    if (!event.currentTarget.contains(event.relatedTarget as Node | null)) {
      setDraggingFiles(false);
    }
  };

  const handlePanelDrop = (event: DragEvent<HTMLDivElement>) => {
    if (!event.dataTransfer.files.length) return;
    event.preventDefault();
    event.stopPropagation();
    setDraggingFiles(false);
    addPendingFiles(Array.from(event.dataTransfer.files));
  };

  const handleMessagesScroll = (event: UIEvent<HTMLDivElement>) => {
    const container = event.currentTarget;
    const distance = container.scrollHeight - container.scrollTop - container.clientHeight;
    scrollToBottomRef.current = distance <= 2;
    dispatchChatState({ showScrollToLatest: distance > 100 });
  };

  const handleScrollToLatest = () => {
    const container = messagesScrollRef.current;
    if (container) container.scrollTop = container.scrollHeight;
    scrollToBottomRef.current = true;
    dispatchChatState({ showScrollToLatest: false });
  };

  const handleToggleMobileSearch = () => {
    const next = !(mobileSearchOpen || Boolean(messageSearch));
    setMobileSearchOpen(next);
    if (!next) {
      setMessageSearch("");
    } else {
      window.requestAnimationFrame(() => messageSearchInputRef.current?.focus());
    }
  };

  const handleVideoCallPatientRequired = () => {
    setSecureStatus(lang === "de" ? "Patient auswählen…" : "Выберите пациента…");
    document.getElementById("chat-patient-context-select")?.focus();
  };

  const normalizedConvoSearch = deNormalize(search);
  const filteredConvos = normalizedConvoSearch
    ? conversations.filter((c) =>
        matchesNormalizedQuery(
          `${c.name} ${c.email} ${roleDisplay(c.role, t)}`,
          normalizedConvoSearch,
        ),
      )
    : conversations;

  const normalizedUserSearch = deNormalize(userSearch);
  const filteredUsers = allUsers.filter(
    (u) =>
      u.is_active &&
      u.id !== myId &&
      (!normalizedUserSearch ||
        matchesNormalizedQuery(u.name, normalizedUserSearch) ||
        matchesNormalizedQuery(u.email, normalizedUserSearch) ||
        matchesNormalizedQuery(u.role, normalizedUserSearch) ||
        matchesNormalizedQuery(roleDisplay(u.role, t), normalizedUserSearch)),
  );

  const messageTimerLabel = formatMessageTimerLabel(messageTimerSeconds, t);
  const normalizedMessageSearch = deNormalize(messageSearch);
  const displayMsgs = sortChatMessages(messages)
    .filter(
      (message) =>
        (!message.expires_at || new Date(message.expires_at).getTime() > expiryClock) &&
        (!normalizedMessageSearch ||
          matchesNormalizedQuery(message.message ?? "", normalizedMessageSearch) ||
          matchesNormalizedQuery(message.attachment_filename ?? "", normalizedMessageSearch)),
    )
    .reverse();

  return {
    t,
    lang,
    myId,
    isPatientUser: user?.role === "patient",
    canViewChat,
    phoneWorkspaceHeight,
    composerNeedsSafeArea,
    draggingFiles,
    loading,
    conversationError,
    filteredConvos,
    search,
    setSearch,
    showNewChat,
    setShowNewChat,
    userSearch,
    setUserSearch,
    usersLoading,
    usersLoaded,
    userError,
    filteredUsers,
    routePeerNotice,
    activePeer,
    activeName,
    activeRole,
    connectionStatus,
    mobileSearchOpen,
    messageSearch,
    setMessageSearch,
    messages,
    displayMsgs,
    messageLoading,
    messageError,
    olderMessagesLoading,
    hasOlderMessages,
    showScrollToLatest,
    expiryClock,
    sending,
    input,
    setInput,
    pendingFiles,
    attachmentUpload,
    secureStatus,
    setSecureStatus,
    messageTimerSeconds,
    setMessageTimerSeconds,
    messageTimerLabel,
    deleteTarget,
    setDeleteTarget,
    deletingMessageId,
    activeSharedPatients,
    hasMultipleSharedPatients,
    sharedPatientById,
    selectedPatientId,
    needsPatientSelection,
    effectivePatientId,
    loadConversations,
    loadUsers,
    loadMessagesForPeer,
    loadOlderMessages,
    loadAttachmentBlob,
    openConversation,
    closeConversation,
    conferencesEnabled,
    conferenceId,
    openConference,
    addPendingFiles,
    removePendingFile,
    handleSelectPatient,
    handleSend,
    retryTextMessage,
    confirmDeleteMessage,
    handlePanelDragOver,
    handlePanelDragLeave,
    handlePanelDrop,
    handleMessagesScroll,
    handleScrollToLatest,
    handleToggleMobileSearch,
    handleVideoCallPatientRequired,
  };
}
