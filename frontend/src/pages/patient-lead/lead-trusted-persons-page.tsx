import { Navigate, useLocation } from "react-router-dom";
import { useAuth } from "@/lib/auth";

export function LeadTrustedPersonsPage() {
  const { user } = useAuth();
  const location = useLocation();
  const params = new URLSearchParams(location.search);
  params.set("step", "disclosure");
  return <Navigate replace to={`${user?.portal_mode === "lead" ? "/" : "/request"}?${params}`} />;
}
