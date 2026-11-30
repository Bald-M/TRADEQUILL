import { useRef, type ReactNode, type RefObject } from "react";
import { Dialog } from "radix-ui";
import { X } from "lucide-react";
import { Button } from "@/components/ui/button";

export function ConfirmationDialog({
  open,
  title,
  description,
  busy,
  confirmLabel,
  onCancel,
  onConfirm,
  children,
  returnFocus,
}: {
  open: boolean;
  title: string;
  description: string;
  busy: boolean;
  confirmLabel: string;
  onCancel: () => void;
  onConfirm: () => void;
  children?: ReactNode;
  returnFocus?: RefObject<HTMLButtonElement | null>;
}) {
  const cancel = useRef<HTMLButtonElement>(null);
  return (
    <Dialog.Root
      open={open}
      onOpenChange={(value) => {
        if (!value && !busy) onCancel();
      }}
    >
      <Dialog.Portal>
        <Dialog.Overlay className="fixed inset-0 z-50 bg-background/80 backdrop-blur-sm" />
        <Dialog.Content
          className="fixed top-1/2 left-1/2 z-50 max-h-[calc(100vh-3rem)] w-[calc(100%-3rem)] max-w-xl -translate-x-1/2 -translate-y-1/2 overflow-y-auto rounded-xl border bg-card p-6 text-card-foreground shadow-lg focus:outline-none"
          onOpenAutoFocus={(event) => {
            event.preventDefault();
            cancel.current?.focus();
          }}
          onCloseAutoFocus={(event) => {
            if (returnFocus) {
              event.preventDefault();
              if (returnFocus.current && !returnFocus.current.disabled)
                returnFocus.current.focus();
            }
          }}
          onEscapeKeyDown={(event) => {
            if (busy) event.preventDefault();
          }}
          onInteractOutside={(event) => {
            if (busy) event.preventDefault();
          }}
        >
          <div className="flex items-start justify-between gap-4">
            <Dialog.Title className="text-lg font-medium">{title}</Dialog.Title>
            <Button
              variant="ghost"
              size="icon"
              aria-label="关闭确认"
              disabled={busy}
              onClick={onCancel}
            >
              <X aria-hidden="true" />
            </Button>
          </div>
          <Dialog.Description className="mt-3 text-sm leading-6">
            {description}
          </Dialog.Description>
          {children}
          <div className="mt-6 flex flex-wrap justify-end gap-3">
            <Button
              ref={cancel}
              variant="outline"
              disabled={busy}
              onClick={onCancel}
            >
              取消
            </Button>
            <Button variant="destructive" disabled={busy} onClick={onConfirm}>
              {confirmLabel}
            </Button>
          </div>
        </Dialog.Content>
      </Dialog.Portal>
    </Dialog.Root>
  );
}
