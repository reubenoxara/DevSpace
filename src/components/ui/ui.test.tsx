import { describe, expect, it } from "vitest";
import { render, screen } from "@testing-library/react";
import { Button } from "./button";
import { StatusDot } from "./status-dot";

describe("Button", () => {
  it("defaults to the secondary variant", () => {
    render(<Button>Cancel</Button>);
    expect(screen.getByRole("button", { name: "Cancel" })).toHaveClass("border-border");
  });

  it("renders the primary variant inverted, white on black", () => {
    render(<Button variant="primary">Run</Button>);
    expect(screen.getByRole("button", { name: "Run" })).toHaveClass("bg-fg", "text-bg");
  });

  it("renders as its child with asChild", () => {
    render(
      <Button asChild>
        <a href="#/tools">Tools</a>
      </Button>,
    );
    expect(screen.getByRole("link", { name: "Tools" })).toHaveClass("rounded-sm");
  });
});

describe("StatusDot", () => {
  it.each([
    ["running", "Running", "bg-accent"],
    ["succeeded", "Succeeded", "bg-success"],
    ["failed", "Failed", "bg-error"],
    ["cancelled", "Cancelled", "bg-fg-subtle"],
    ["scheduled", "Scheduled", "bg-warning"],
  ] as const)("shows %s as '%s'", (status, label, colour) => {
    const { container } = render(<StatusDot status={status} />);
    expect(screen.getByText(label)).toBeInTheDocument();
    expect(container.querySelector("[aria-hidden]")).toHaveClass(colour);
  });

  it("keeps an accessible label when the text is hidden", () => {
    render(<StatusDot status="failed" showLabel={false} />);
    expect(screen.getByLabelText("Failed")).toBeInTheDocument();
  });
});
