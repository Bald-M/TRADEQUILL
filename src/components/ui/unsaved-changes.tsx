import {
  createContext,
  useCallback,
  useContext,
  useEffect,
  useId,
  useMemo,
  useRef,
  useState,
  type ReactNode,
  type RefObject,
} from "react";
import { Dialog } from "radix-ui";
import { Button } from "@/components/ui/button";

export type UnsavedForm = {
  /** The form holds input that has not been written yet. */
  dirty: boolean;
  /** A write for this form is running and must not be repeated or unmounted. */
  busy: boolean;
  /** Runs the form's own validation and save; true only when saved and refreshed. */
  save: () => Promise<boolean>;
  /** Clears a draft when navigation keeps its form mounted. */
  discard?: () => void;
  /** Saved before other drafts, for edits a later stage change would reject. */
  saveFirst?: boolean;
};

type Registry = {
  register: (id: string, form: RefObject<UnsavedForm>) => () => void;
  changed: () => void;
};

const RegistryContext = createContext<Registry | null>(null);
const GuardContext = createContext<{
  guard: (action: () => void) => void;
  saving: boolean;
}>({ guard: (action) => action(), saving: false });

/** Compares the current draft with its first rendered value. */
export function useDraftChanged(value: unknown) {
  const [initial] = useState(() => JSON.stringify(value));
  return JSON.stringify(value) !== initial;
}

export function useUnsavedChanges(form: UnsavedForm) {
  const registry = useContext(RegistryContext);
  const id = useId();
  const latest = useRef(form);
  latest.current = form;
  useEffect(() => registry?.register(id, latest), [registry, id]);
  useEffect(() => registry?.changed(), [registry, form.dirty, form.busy]);
}

/** Runs an in-app page change only after unsaved input has been handled. */
export function useGuardedNavigation() {
  return useContext(GuardContext).guard;
}

/** True while a form write runs; page changes wait for it. */
export function useNavigationSaving() {
  return useContext(GuardContext).saving;
}

export function UnsavedChangesProvider({ children }: { children: ReactNode }) {
  const forms = useRef(new Map<string, RefObject<UnsavedForm>>());
  const [busy, setBusy] = useState(false);
  const [leaving, setLeaving] = useState(false);
  const [pending, setPending] = useState<{ action: () => void } | null>(null);
  const pendingRef = useRef<{ action: () => void } | null>(null);
  const leavingRef = useRef(false);
  const returnFocus = useRef<HTMLElement | null>(null);
  const lastFocus = useRef<HTMLElement | null>(null);
  const keepEditing = useRef<HTMLButtonElement>(null);

  // WebKit does not focus clicked buttons, so remember the last focused field.
  useEffect(() => {
    const remember = (event: FocusEvent) => {
      if (event.target instanceof HTMLElement && !pendingRef.current)
        lastFocus.current = event.target;
    };
    document.addEventListener("focusin", remember);
    return () => document.removeEventListener("focusin", remember);
  }, []);

  const changed = useCallback(() => {
    setBusy([...forms.current.values()].some((form) => form.current.busy));
  }, []);
  const registry = useMemo<Registry>(
    () => ({
      register(id, form) {
        forms.current.set(id, form);
        changed();
        return () => {
          forms.current.delete(id);
          changed();
        };
      },
      changed,
    }),
    [changed],
  );

  const restoreFocus = () => {
    const active = document.activeElement;
    if (active && active !== document.body) return;
    const target = returnFocus.current;
    if (target?.isConnected && !target.hasAttribute("disabled")) target.focus();
  };

  const guard = useCallback((action: () => void) => {
    if (pendingRef.current || leavingRef.current) return;
    const list = [...forms.current.values()].map((form) => form.current);
    if (list.some((form) => form.busy)) return;
    if (!list.some((form) => form.dirty)) {
      action();
      return;
    }
    const active = document.activeElement;
    returnFocus.current =
      active instanceof HTMLElement && active !== document.body
        ? active
        : lastFocus.current;
    pendingRef.current = { action };
    setPending(pendingRef.current);
  }, []);

  const close = () => {
    pendingRef.current = null;
    setPending(null);
  };

  const discard = () => {
    const target = pendingRef.current;
    for (const ref of forms.current.values()) {
      if (ref.current.dirty) ref.current.discard?.();
    }
    close();
    target?.action();
  };

  const saveAndLeave = async () => {
    const target = pendingRef.current;
    if (!target || leavingRef.current) return;
    close();
    leavingRef.current = true;
    setLeaving(true);
    let saved = true;
    try {
      // Let the dialog release focus first, so forms can show and focus their errors.
      await new Promise((resolve) => requestAnimationFrame(resolve));
      const ordered = [...forms.current].sort(
        ([, a], [, b]) =>
          Number(!!b.current.saveFirst) - Number(!!a.current.saveFirst),
      );
      for (const [id, ref] of ordered) {
        // A form unmounted by an earlier save has nothing left to save.
        if (!forms.current.has(id)) continue;
        const form = ref.current;
        if (form.dirty && !(await form.save())) {
          saved = false;
          break;
        }
      }
    } catch {
      saved = false;
    } finally {
      leavingRef.current = false;
      setLeaving(false);
    }
    if (saved) target.action();
    // Forms move focus to their own error; otherwise return to the trigger.
    requestAnimationFrame(restoreFocus);
  };

  const value = useMemo(
    () => ({ guard, saving: busy || leaving }),
    [guard, busy, leaving],
  );

  return (
    <RegistryContext.Provider value={registry}>
      <GuardContext.Provider value={value}>
        {children}
        <Dialog.Root
          open={pending !== null}
          onOpenChange={(open) => {
            if (!open) close();
          }}
        >
          <Dialog.Portal>
            <Dialog.Overlay className="fixed inset-0 z-50 bg-background/80 backdrop-blur-sm" />
            <Dialog.Content
              className="fixed top-1/2 left-1/2 z-50 max-h-[calc(100vh-3rem)] w-[calc(100%-3rem)] max-w-md -translate-x-1/2 -translate-y-1/2 overflow-y-auto rounded-xl border bg-card p-6 text-card-foreground shadow-lg focus:outline-none"
              onOpenAutoFocus={(event) => {
                event.preventDefault();
                keepEditing.current?.focus();
              }}
              onCloseAutoFocus={(event) => {
                event.preventDefault();
                restoreFocus();
              }}
            >
              <Dialog.Title className="text-lg font-medium">
                有未保存的内容
              </Dialog.Title>
              <Dialog.Description className="mt-3 text-sm leading-6">
                当前表单中的输入尚未保存。离开页面前，请选择保存、放弃，或留下继续编辑。
              </Dialog.Description>
              <div className="mt-6 flex flex-wrap justify-end gap-3">
                <Button ref={keepEditing} variant="outline" onClick={close}>
                  继续编辑
                </Button>
                <Button variant="destructive" onClick={discard}>
                  放弃并离开
                </Button>
                <Button onClick={() => void saveAndLeave()}>保存后离开</Button>
              </div>
            </Dialog.Content>
          </Dialog.Portal>
        </Dialog.Root>
      </GuardContext.Provider>
    </RegistryContext.Provider>
  );
}
