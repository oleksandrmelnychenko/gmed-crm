import { useAuth } from "@/lib/auth";

import { PatientFeedbackWorkspace } from "./ui/patient-feedback-workspace";
import { StaffFeedbackWorkspace } from "./ui/staff-feedback-workspace";

export function FeedbackPage() {
  const { user } = useAuth();
  if (user?.role === "patient") return <PatientFeedbackWorkspace />;
  return <StaffFeedbackWorkspace />;
}
