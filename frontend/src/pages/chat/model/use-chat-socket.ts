import { useEffect, type RefObject, type SetStateAction } from "react";

import { openMessagesSocket } from "../data/chat-api";
import type { ChatConnectionStatus } from "./chat-page-state";
import type { ChatStreamEvent, Message } from "./types";

export function useChatSocket({
  canViewChat,
  myId,
  activePeerRef,
  loadConversations,
  loadMessagesForPeer,
  setConnectionStatus,
  setMessages,
}: {
  canViewChat: boolean;
  myId: string;
  activePeerRef: RefObject<string | null>;
  loadConversations: () => Promise<void>;
  loadMessagesForPeer: (
    peerId: string,
    markRead?: boolean,
    preserveHistory?: boolean,
  ) => Promise<void>;
  setConnectionStatus: (value: SetStateAction<ChatConnectionStatus>) => void;
  setMessages: (value: SetStateAction<Message[]>) => void;
}) {
  useEffect(() => {
    if (!canViewChat) return;
    let socket: WebSocket | null = null;
    let reconnectTimer: number | undefined;
    let handshakeTimer: number | undefined;
    let disposed = false;
    let connecting = false;
    let reconnectAttempt = 0;
    let connected = false;
    let refreshing = false;
    let refreshQueued = false;
    let lastRefresh = 0;

    const refresh = async () => {
      if (disposed || !navigator.onLine || document.visibilityState !== "visible") return;
      if (refreshing) {
        refreshQueued = true;
        return;
      }
      refreshing = true;
      lastRefresh = Date.now();
      try {
        const peer = activePeerRef.current;
        await Promise.allSettled([
          loadConversations(),
          ...(peer ? [loadMessagesForPeer(peer, true)] : []),
        ]);
      } finally {
        refreshing = false;
        if (refreshQueued && !disposed) {
          refreshQueued = false;
          void refresh();
        }
      }
    };

    const scheduleReconnect = () => {
      if (disposed || reconnectTimer !== undefined) return;
      connected = false;
      if (!navigator.onLine) {
        setConnectionStatus("offline");
        return;
      }
      setConnectionStatus("reconnecting");
      const delay = Math.min(30_000, 1_000 * 2 ** Math.min(reconnectAttempt++, 5));
      reconnectTimer = window.setTimeout(() => {
        reconnectTimer = undefined;
        void connect();
      }, delay + Math.floor(delay * 0.2 * Math.random()));
    };

    const connect = async () => {
      if (disposed || connecting || connected || socket) return;
      if (!navigator.onLine) {
        setConnectionStatus("offline");
        return;
      }
      connecting = true;
      setConnectionStatus(reconnectAttempt ? "reconnecting" : "connecting");
      try {
        const next = await openMessagesSocket();
        if (disposed) {
          next?.close();
          return;
        }
        if (!next) {
          scheduleReconnect();
          return;
        }
        socket = next;
        handshakeTimer = window.setTimeout(() => next.close(), 10_000);
        next.onmessage = (event) => {
          if (disposed || socket !== next) return;
          let payload: ChatStreamEvent;
          try {
            payload = JSON.parse(event.data) as ChatStreamEvent;
          } catch {
            return;
          }
          if (!payload || payload.user_id !== myId) return;
          if (payload.type === "messages.connected") {
            window.clearTimeout(handshakeTimer);
            connected = true;
            reconnectAttempt = 0;
            setConnectionStatus("connected");
            void refresh();
            return;
          }
          if (
            !connected ||
            ![
              "message_created",
              "message_updated",
              "message_deleted",
              "conversation_read",
            ].includes(payload.type)
          ) {
            return;
          }
          if (payload.type === "message_deleted" && payload.peer_id === activePeerRef.current) {
            setMessages((current) =>
              current.filter((message) => message.id !== payload.message_id),
            );
          }
          void refresh();
        };
        next.onerror = () => next.close();
        next.onclose = () => {
          if (socket !== next) return;
          window.clearTimeout(handshakeTimer);
          socket = null;
          scheduleReconnect();
        };
      } catch {
        scheduleReconnect();
      } finally {
        connecting = false;
      }
    };

    const resume = () => {
      if (document.visibilityState !== "visible") return;
      void refresh();
      if (!connected) {
        window.clearTimeout(reconnectTimer);
        reconnectTimer = undefined;
        void connect();
      }
    };

    const offline = () => {
      setConnectionStatus("offline");
      connected = false;
      socket?.close();
    };

    reconnectTimer = window.setTimeout(() => {
      reconnectTimer = undefined;
      void connect();
    }, 0);
    const poll = window.setInterval(() => {
      if (!connected || Date.now() - lastRefresh >= 30_000) void refresh();
    }, 5_000);
    window.addEventListener("online", resume);
    window.addEventListener("offline", offline);
    window.addEventListener("focus", resume);
    document.addEventListener("visibilitychange", resume);
    return () => {
      disposed = true;
      window.clearTimeout(reconnectTimer);
      window.clearTimeout(handshakeTimer);
      window.clearInterval(poll);
      window.removeEventListener("online", resume);
      window.removeEventListener("offline", offline);
      window.removeEventListener("focus", resume);
      document.removeEventListener("visibilitychange", resume);
      socket?.close();
    };
  }, [canViewChat, loadConversations, loadMessagesForPeer, myId]);
}
