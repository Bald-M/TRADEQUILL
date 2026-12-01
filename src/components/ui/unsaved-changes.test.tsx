// @vitest-environment jsdom
import "@testing-library/jest-dom/vitest";
import { cleanup, render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, expect, it, vi } from "vitest";
import {
  UnsavedChangesProvider,
  useGuardedNavigation,
  useUnsavedChanges,
} from "./unsaved-changes";

afterEach(cleanup);

function Draft({
  save,
  saveFirst,
}: {
  save: () => Promise<boolean>;
  saveFirst?: boolean;
}) {
  useUnsavedChanges({ dirty: true, busy: false, save, saveFirst });
  return null;
}

function Leave({ onLeave }: { onLeave: () => void }) {
  const guard = useGuardedNavigation();
  return <button onClick={() => guard(onLeave)}>离开</button>;
}

it("saves drafts marked saveFirst before drafts registered earlier", async () => {
  const user = userEvent.setup();
  const order: string[] = [];
  const onLeave = vi.fn();
  render(
    <UnsavedChangesProvider>
      <Draft
        save={async () => {
          order.push("stage");
          return true;
        }}
      />
      <Draft
        saveFirst
        save={async () => {
          order.push("shipment");
          return true;
        }}
      />
      <Leave onLeave={onLeave} />
    </UnsavedChangesProvider>,
  );
  await user.click(screen.getByRole("button", { name: "离开" }));
  await user.click(screen.getByRole("button", { name: "保存后离开" }));
  await waitFor(() => expect(onLeave).toHaveBeenCalledOnce());
  expect(order).toEqual(["shipment", "stage"]);
});
