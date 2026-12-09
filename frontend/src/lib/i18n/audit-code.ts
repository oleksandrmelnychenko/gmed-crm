/** "update_invoice_status" → "Update invoice status": readable, never "unknown". */
export function humanizeAuditCode(code: string): string {
  const words = code.replace(/[._\s]+/g, " ").trim();
  return words ? words.charAt(0).toUpperCase() + words.slice(1) : code;
}
