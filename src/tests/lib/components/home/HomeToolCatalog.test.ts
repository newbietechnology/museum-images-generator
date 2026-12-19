import { fireEvent, render, screen } from "@testing-library/svelte";
import { describe, expect, it } from "vitest";
import HomeToolCatalog from "$lib/components/home/HomeToolCatalog.svelte";

describe("HomeToolCatalog", () => {
  it("renders all six tools by default with 'Semua' active", () => {
    render(HomeToolCatalog);

    expect(screen.getByRole("button", { name: "Semua" })).toHaveAttribute(
      "aria-pressed",
      "true",
    );
    expect(screen.getAllByRole("heading", { level: 2 })).toHaveLength(6);
    expect(screen.getByText("Kompres Gambar")).toBeInTheDocument();
    expect(screen.getByText("Hapus Latar Belakang")).toBeInTheDocument();
    expect(screen.getByText("Konversi Format")).toBeInTheDocument();
    expect(screen.getByText("Thumbnail Generator")).toBeInTheDocument();
    expect(screen.getByText("Tingkatkan Gambar")).toBeInTheDocument();
    expect(screen.getByText("Hapus Object")).toBeInTheDocument();
  });

  it("filters visible tools when selecting category tabs and resets on 'Semua'", async () => {
    render(HomeToolCatalog);

    const editTab = screen.getByRole("button", { name: "Edit" });
    await fireEvent.click(editTab);

    expect(editTab).toHaveAttribute("aria-pressed", "true");
    expect(screen.getByRole("button", { name: "Semua" })).toHaveAttribute(
      "aria-pressed",
      "false",
    );
    expect(screen.getAllByRole("heading", { level: 2 })).toHaveLength(2);
    expect(screen.getByText("Kompres Gambar")).toBeInTheDocument();
    expect(screen.getByText("Hapus Latar Belakang")).toBeInTheDocument();
    expect(screen.queryByText("Tingkatkan Gambar")).not.toBeInTheDocument();

    const aiTab = screen.getByRole("button", { name: "AI" });
    await fireEvent.click(aiTab);

    expect(aiTab).toHaveAttribute("aria-pressed", "true");
    expect(screen.getAllByRole("heading", { level: 2 })).toHaveLength(2);
    expect(screen.getByText("Tingkatkan Gambar")).toBeInTheDocument();
    expect(screen.getByText("Hapus Object")).toBeInTheDocument();

    await fireEvent.click(screen.getByRole("button", { name: "Semua" }));
    expect(screen.getAllByRole("heading", { level: 2 })).toHaveLength(6);
  });
});
