// @vitest-environment jsdom
import "@testing-library/jest-dom/vitest";
import { useState } from "react";
import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, describe, expect, it, vi } from "vitest";
import { Checkbox } from "./checkbox";
import { FileInput } from "./file-input";
import { Input, Textarea } from "./input";

afterEach(cleanup);

describe("Input and Textarea", () => {
  it("keep native semantics, labels and error descriptions", () => {
    render(
      <>
        <label htmlFor="email">电子邮箱</label>
        <Input
          id="email"
          type="email"
          aria-invalid
          aria-describedby="email-error"
        />
        <p id="email-error">邮箱格式不正确。</p>
        <label htmlFor="amount">金额</label>
        <Input id="amount" inputMode="decimal" />
        <label htmlFor="notes">备注</label>
        <Textarea id="notes" rows={3} disabled />
      </>,
    );
    const email = screen.getByLabelText("电子邮箱");
    expect(email).toHaveAttribute("type", "email");
    expect(email).toBeInvalid();
    expect(email).toHaveAccessibleDescription("邮箱格式不正确。");
    expect(screen.getByLabelText("金额")).toHaveAttribute(
      "inputmode",
      "decimal",
    );
    expect(screen.getByLabelText("备注").tagName).toBe("TEXTAREA");
    expect(screen.getByLabelText("备注")).toBeDisabled();
  });

  it("keeps number inputs as spinbuttons without native spinner styling", () => {
    render(<Input aria-label="数量" type="number" min="1" step="1" />);
    const quantity = screen.getByRole("spinbutton", { name: "数量" });
    expect(quantity.className).toContain("[appearance:textfield]");
  });
});

describe("Checkbox", () => {
  it("toggles with a label click and the Space key", async () => {
    const user = userEvent.setup();
    function Controlled() {
      const [checked, setChecked] = useState(false);
      return (
        <label>
          <Checkbox
            checked={checked}
            onChange={(event) => setChecked(event.target.checked)}
          />
          包含归档
        </label>
      );
    }
    render(<Controlled />);
    const box = screen.getByRole("checkbox", { name: "包含归档" });
    await user.click(screen.getByText("包含归档"));
    expect(box).toBeChecked();
    box.focus();
    await user.keyboard(" ");
    expect(box).not.toBeChecked();
  });

  it("stays unchangeable when disabled", async () => {
    const user = userEvent.setup();
    const onChange = vi.fn();
    render(<Checkbox aria-label="已确认" disabled onChange={onChange} />);
    await user.click(screen.getByRole("checkbox", { name: "已确认" }));
    expect(onChange).not.toHaveBeenCalled();
  });
});

describe("FileInput", () => {
  it("shows the chosen name and ignores a cancelled picker", async () => {
    const user = userEvent.setup();
    const onFileSelect = vi.fn();
    render(
      <>
        <label htmlFor="file">选择文件 *</label>
        <FileInput id="file" accept=".txt" onFileSelect={onFileSelect} />
      </>,
    );
    const input = screen.getByLabelText("选择文件 *");
    expect(input).toHaveAccessibleDescription("未选择文件");
    const file = new File(["a"], "一个很长很长的产品说明书文件名.txt");
    await user.upload(input, file);
    expect(onFileSelect).toHaveBeenCalledWith(file);
    expect(input).toHaveAccessibleDescription(
      "一个很长很长的产品说明书文件名.txt",
    );
    fireEvent.change(input, { target: { files: [] } });
    expect(onFileSelect).toHaveBeenCalledTimes(1);
    expect(
      screen.getByText("一个很长很长的产品说明书文件名.txt"),
    ).toBeInTheDocument();
  });

  it("accepts the same file again after it was chosen", async () => {
    const user = userEvent.setup();
    const onFileSelect = vi.fn();
    render(<FileInput aria-label="资料文件" onFileSelect={onFileSelect} />);
    const file = new File(["a"], "manual.txt");
    await user.upload(screen.getByLabelText("资料文件"), file);
    await user.upload(screen.getByLabelText("资料文件"), file);
    expect(onFileSelect).toHaveBeenCalledTimes(2);
  });
});
