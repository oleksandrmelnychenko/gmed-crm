type AccessOf = { access_kind?: string | null; minor?: boolean | null };

export function actsAsGuardian(request: AccessOf): boolean {
  return request.access_kind === "guardian" || staffForChild(request);
}

export function staffForChild(request: AccessOf): boolean {
  return request.access_kind === "staff" && request.minor === true;
}
