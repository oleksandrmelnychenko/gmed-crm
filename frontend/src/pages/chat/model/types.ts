export interface ChatSharedPatient {
  id: string;
  name: string;
  patient_id?: string | null;
}

export interface Conversation {
  user_id: string;
  name: string;
  email: string;
  role: string;
  last_message: string;
  last_at: string;
  is_read: boolean;
  last_read_at?: string | null;
  is_mine: boolean;
  unread: number;
  is_e2e?: boolean;
  shared_patients?: ChatSharedPatient[];
}

export interface Message {
  id: string;
  from_user: string;
  to_user: string;
  patient_id?: string | null;
  message: string | null;
  /** Old end-to-end envelope; messages are encrypted on the server since 2026-10-07. */
  is_e2e?: boolean;
  e2e_algorithm?: string | null;
  e2e_ciphertext?: string | null;
  e2e_nonce?: string | null;
  e2e_salt?: string | null;
  sender_key_fingerprint?: string | null;
  recipient_key_fingerprint?: string | null;
  is_read: boolean;
  read_at: string | null;
  created_at: string;
  expires_at?: string | null;
  client_message_id?: string | null;
  delivery_state?: "sending" | "failed";
  decryption_failed?: boolean;
  retry_expires_in_seconds?: number;
  attachment_filename: string | null;
  attachment_mime: string | null;
  attachment_size: number | null;
  attachment_key: string | null;
  attachment_is_e2e?: boolean;
  attachment_e2e_algorithm?: string | null;
  attachment_e2e_nonce?: string | null;
  attachment_e2e_salt?: string | null;
  converted_from_e2e_at?: string | null;
  attachment_converted_from_e2e_at?: string | null;
}

export interface UserItem {
  id: string;
  name: string;
  email: string;
  role: string;
  is_active: boolean;
  shared_patients?: ChatSharedPatient[];
}

export type ChatStreamEvent = {
  type: "messages.connected";
  user_id: string;
} | {
  type: "message_created" | "message_updated" | "message_deleted" | "conversation_read";
  user_id: string;
  peer_id: string;
  message_id?: string | null;
}
