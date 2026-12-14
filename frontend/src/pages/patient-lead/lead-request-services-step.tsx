import { memo } from "react";
import { Popover } from "@base-ui/react/popover";
import { Info, X } from "lucide-react";

export const ServiceInfo = memo(function ServiceInfo({ title, text, more, close }: { title: string; text: string; more: string; close: string }) {
  return (
    <Popover.Root>
      <Popover.Trigger
        aria-label={`${more}: ${title}`}
        title={more}
        className="mt-0.5 inline-flex size-11 shrink-0 items-center justify-center rounded-md text-muted-foreground outline-none hover:text-foreground focus-visible:ring-2 focus-visible:ring-ring sm:mt-1 sm:size-7"
      >
        <Info className="size-4" />
      </Popover.Trigger>
      <Popover.Portal>
        <Popover.Positioner side="bottom" align="end" sideOffset={6} collisionPadding={12} className="z-50">
          <Popover.Popup className="w-[min(22rem,calc(100vw-2rem))] rounded-lg border border-border bg-popover p-3 text-popover-foreground shadow-lg outline-none">
            <div className="flex items-start justify-between gap-3">
              <Popover.Title className="text-sm font-semibold leading-5">{title}</Popover.Title>
              <Popover.Close aria-label={close} className="-mr-1.5 -mt-1.5 inline-flex size-10 shrink-0 items-center justify-center rounded-full text-muted-foreground hover:bg-muted hover:text-foreground sm:-m-1 sm:size-6">
                <X className="size-4 sm:size-3.5" />
              </Popover.Close>
            </div>
            <Popover.Description className="mt-2 text-sm leading-5 text-muted-foreground">{text}</Popover.Description>
          </Popover.Popup>
        </Popover.Positioner>
      </Popover.Portal>
    </Popover.Root>
  );
});
