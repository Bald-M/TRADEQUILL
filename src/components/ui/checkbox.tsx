import type { ComponentProps } from "react";
import { Check } from "lucide-react";
import { cn } from "@/lib/utils";

type CheckboxProps = Omit<ComponentProps<"input">, "type">;

// A native checkbox keeps form semantics, Space toggling and label clicks; only the box is restyled.
function Checkbox({ className, ...props }: CheckboxProps) {
  return (
    <span
      data-slot="checkbox"
      className={cn(
        "inline-grid size-4 shrink-0 place-items-center has-disabled:opacity-50",
        className,
      )}
    >
      <input
        type="checkbox"
        className="peer col-start-1 row-start-1 size-4 cursor-pointer appearance-none rounded-[4px] border border-input bg-background outline-none transition-colors checked:border-primary checked:bg-primary focus-visible:ring-2 focus-visible:ring-ring focus-visible:ring-offset-2 focus-visible:ring-offset-background disabled:cursor-not-allowed aria-invalid:border-destructive aria-invalid:ring-2 aria-invalid:ring-destructive/20 dark:aria-invalid:ring-destructive/40 dark:bg-input/30 dark:checked:bg-primary"
        {...props}
      />
      <Check
        aria-hidden="true"
        strokeWidth={3}
        className="pointer-events-none invisible col-start-1 row-start-1 size-3 text-primary-foreground peer-checked:visible"
      />
    </span>
  );
}

export { Checkbox };
