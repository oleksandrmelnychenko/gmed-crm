export type NewestLoadGuard = {
  begin(): number;
  claim(ticket: number): boolean;
};

export function createNewestLoadGuard(): NewestLoadGuard {
  let issued = 0;
  let written = 0;
  return {
    begin() {
      issued += 1;
      return issued;
    },
    claim(ticket) {
      if (ticket < written) return false;
      written = ticket;
      return true;
    },
  };
}
