import { fireEvent, render, screen } from "@testing-library/svelte";
import { describe, expect, it } from "vitest";
import HomeToolCatalog from "$lib/components/home/HomeToolCatalog.svelte";
import * as m from "$lib/paraglide/messages";

describe("HomeToolCatalog", () => {
  it("renders all six tools by default with 'm.home_category_all()' active", () => {
    render(HomeToolCatalog);

    expect(screen.getByRole("button", { name: m.home_category_all() })).toHaveAttribute(
      "aria-pressed",
      "true",
    );
    expect(screen.getAllByRole("heading", { level: 2 })).toHaveLength(6);
    expect(screen.getByText(m.home_tool_compress_title())).toBeInTheDocument();
    expect(screen.getByText(m.home_tool_remove_bg_title())).toBeInTheDocument();
    expect(screen.getByText(m.home_tool_convert_title())).toBeInTheDocument();
    expect(screen.getByText(m.home_tool_thumbnail_title())).toBeInTheDocument();
    expect(screen.getByText(m.home_tool_enhance_title())).toBeInTheDocument();
    expect(screen.getByText(m.home_tool_erase_title())).toBeInTheDocument();
  });

  it("filters visible tools when selecting category tabs and resets on 'Semua'", async () => {
    render(HomeToolCatalog);

    const editTab = screen.getByRole("button", { name: "Edit" });
    await fireEvent.click(editTab);

    expect(editTab).toHaveAttribute("aria-pressed", "true");
    expect(screen.getByRole("button", { name: m.home_category_all() })).toHaveAttribute(
      "aria-pressed",
      "false",
    );
    expect(screen.getAllByRole("heading", { level: 2 })).toHaveLength(2);
    expect(screen.getByText(m.home_tool_compress_title())).toBeInTheDocument();
    expect(screen.getByText(m.home_tool_remove_bg_title())).toBeInTheDocument();
    expect(screen.queryByText(m.home_tool_enhance_title())).not.toBeInTheDocument();

    const aiTab = screen.getByRole("button", { name: "AI" });
    await fireEvent.click(aiTab);

    expect(aiTab).toHaveAttribute("aria-pressed", "true");
    expect(screen.getAllByRole("heading", { level: 2 })).toHaveLength(2);
    expect(screen.getByText(m.home_tool_enhance_title())).toBeInTheDocument();
    expect(screen.getByText(m.home_tool_erase_title())).toBeInTheDocument();

    await fireEvent.click(screen.getByRole("button", { name:  m.home_category_all()}));
    expect(screen.getAllByRole("heading", { level: 2 })).toHaveLength(6);
  });
});
