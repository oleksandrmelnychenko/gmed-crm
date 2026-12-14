import type { ComponentProps } from "react";
import { OrderPlanningContext } from "../order-planning-context";
import { OrderPlanningWorkspace } from "../order-planning-workspace";

export type OrderPlanningSectionProps = ComponentProps<
  typeof OrderPlanningWorkspace
>;

export function OrderPlanningSection(props: OrderPlanningSectionProps) {
  return (
    <>
      <OrderPlanningContext
        patientId={props.detailPatientId}
        dateFrom={props.orderDetail.date_from}
        dateTo={props.orderDetail.date_to}
        lang={props.lang}
      />
      <OrderPlanningWorkspace {...props} />
    </>
  );
}
