import { useId, useRef, useState, type ComponentProps } from "react";
import { FileUp } from "lucide-react";
import { buttonVariants } from "@/components/ui/button";
import { cn } from "@/lib/utils";

type FileInputProps = Omit<
  ComponentProps<"input">,
  "type" | "value" | "onChange" | "multiple"
> & {
  /** Called only when a file is chosen; cancelling the system picker keeps the current state. */
  onFileSelect: (file: File) => void;
  buttonLabel?: string;
  emptyLabel?: string;
};

// The native input stays focusable and labelled; the visible button and file name are presentation.
function FileInput({
  id,
  className,
  disabled,
  onFileSelect,
  buttonLabel = "选择文件",
  emptyLabel = "未选择文件",
  "aria-describedby": describedBy,
  ...props
}: FileInputProps) {
  const ref = useRef<HTMLInputElement>(null);
  const [fileName, setFileName] = useState("");
  const nameId = `${useId()}-name`;

  return (
    <div
      data-slot="file-input"
      className={cn(
        "group flex min-h-10 w-full min-w-0 items-center gap-3 rounded-md border border-input bg-background px-2 py-1.5 text-sm transition-colors has-focus-visible:border-ring has-focus-visible:ring-2 has-focus-visible:ring-ring/30 has-aria-invalid:border-destructive has-aria-invalid:ring-2 has-aria-invalid:ring-destructive/20 has-disabled:cursor-not-allowed has-disabled:opacity-50 dark:has-aria-invalid:ring-destructive/40",
        className,
      )}
    >
      <input
        ref={ref}
        id={id}
        type="file"
        disabled={disabled}
        className="sr-only"
        {...props}
        aria-describedby={[describedBy, nameId].filter(Boolean).join(" ")}
        onChange={(event) => {
          const file = event.target.files?.[0];
          // Reset so choosing the same file again still fires a change.
          event.target.value = "";
          if (!file) return;
          setFileName(file.name);
          onFileSelect(file);
        }}
      />
      <span
        aria-hidden="true"
        onClick={() => {
          if (!disabled) ref.current?.click();
        }}
        className={cn(
          buttonVariants({ variant: "outline", size: "sm" }),
          "cursor-pointer group-has-disabled:cursor-not-allowed",
        )}
      >
        <FileUp />
        {buttonLabel}
      </span>
      <span
        id={nameId}
        className={cn(
          "min-w-0 flex-1 break-all",
          !fileName && "text-muted-foreground",
        )}
      >
        {fileName || emptyLabel}
      </span>
    </div>
  );
}

export { FileInput };
