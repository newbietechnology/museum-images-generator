import { render, screen } from "@testing-library/svelte";
import { beforeEach, describe, expect, it } from "vitest";
import MaintenancePage from "../../routes/maintenance/+page.svelte";
import { setLocale } from "$lib/paraglide/runtime";

describe("/maintenance route", () => {
  beforeEach(() => {
    localStorage.clear();
    void setLocale("en", { reload: false });
  });

  it("renders localized maintenance heading, body, illustration, and Back to Home link", () => {
    const { container } = render(MaintenancePage);

    expect(
      screen.getByRole("heading", {
        level: 1,
        name: "This Feature Is Under Development",
      }),
    ).toBeInTheDocument();
    expect(
      screen.getByText(
        "This tool is temporarily unavailable. Please check back soon for the latest update.",
      ),
    ).toBeInTheDocument();

    const backLink = screen.getByRole("link", { name: "Back to Home" });
    expect(backLink).toHaveAttribute("href", "/");

    const illustration = container.querySelector(
      'img[src="/img/maintenance/illustration.png"]',
    );
    expect(illustration).not.toBeNull();
  });

  it("renders Bahasa Indonesia copy when locale is id", () => {
    void setLocale("id", { reload: false });
    render(MaintenancePage);

    expect(
      screen.getByRole("heading", {
        level: 1,
        name: "Fitur Ini Sedang Dalam Tahap Pengembangan",
      }),
    ).toBeInTheDocument();
    expect(
      screen.getByRole("link", { name: "Kembali ke Beranda" }),
    ).toHaveAttribute("href", "/");
  });
});
