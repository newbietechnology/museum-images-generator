import { fireEvent, render, screen } from "@testing-library/svelte";
import { beforeEach, describe, expect, it, vi } from "vitest";
import FontSizeSwitcher from "$lib/components/settings/FontSizeSwitcher.svelte";
import LanguageSwitcher from "$lib/components/settings/LanguageSwitcher.svelte";
import ThemeSwitcher from "$lib/components/settings/ThemeSwitcher.svelte";
import { setLocale } from "$lib/paraglide/runtime";

describe("Appearance switcher components", () => {
  beforeEach(() => {
    localStorage.clear();
    void setLocale("en", { reload: false });
  });

  it("renders ThemeSwitcher with accessible radio states and emits changes", async () => {
    const onChange = vi.fn();
    render(ThemeSwitcher, {
      props: {
        value: "system",
        onChange,
      },
    });

    expect(
      screen.getByRole("radiogroup", { name: "Theme" }),
    ).toBeInTheDocument();

    const lightRadio = screen.getByRole("radio", { name: "Light" });
    const darkRadio = screen.getByRole("radio", { name: "Dark" });
    const systemRadio = screen.getByRole("radio", { name: "System" });

    expect(systemRadio).toHaveAttribute("aria-checked", "true");
    expect(lightRadio).toHaveAttribute("aria-checked", "false");
    expect(darkRadio).toHaveAttribute("aria-checked", "false");

    await fireEvent.click(darkRadio);
    expect(onChange).toHaveBeenCalledTimes(1);
    expect(onChange).toHaveBeenCalledWith("dark");

    // Re-clicking active option does not re-emit
    await fireEvent.click(systemRadio);
    expect(onChange).toHaveBeenCalledTimes(1);
  });

  it("localizes ThemeSwitcher, LanguageSwitcher, and FontSizeSwitcher labels in Bahasa Indonesia", () => {
    void setLocale("id", { reload: false });

    const { unmount } = render(ThemeSwitcher, {
      props: { value: "dark", onChange: vi.fn() },
    });

    expect(
      screen.getByRole("radiogroup", { name: "Tema" }),
    ).toBeInTheDocument();
    expect(screen.getByRole("radio", { name: "Terang" })).toBeInTheDocument();
    expect(screen.getByRole("radio", { name: "Gelap" })).toHaveAttribute(
      "aria-checked",
      "true",
    );
    expect(
      screen.getByRole("radio", { name: "Ikuti Sistem" }),
    ).toBeInTheDocument();

    unmount();

    const langView = render(LanguageSwitcher, {
      props: { value: "id", onChange: vi.fn() },
    });
    expect(screen.getByRole("combobox", { name: "Bahasa" })).toHaveTextContent(
      "Bahasa Indonesia",
    );
    langView.unmount();

    render(FontSizeSwitcher, {
      props: { value: "lg", onChange: vi.fn() },
    });
    expect(
      screen.getByRole("combobox", { name: "Ukuran Teks" }),
    ).toHaveTextContent("Besar");
  });

  it("renders LanguageSwitcher and FontSizeSwitcher options and emits selection changes", async () => {
    const onLanguageChange = vi.fn();
    const langView = render(LanguageSwitcher, {
      props: { value: "en", onChange: onLanguageChange },
    });

    const langTrigger = screen.getByRole("combobox", { name: "Language" });
    expect(langTrigger).toHaveTextContent("English");

    await fireEvent.click(langTrigger);
    const idOption = await screen.findByRole("option", {
      name: "Bahasa Indonesia",
    });
    await fireEvent.pointerDown(idOption);
    await fireEvent.pointerUp(idOption);
    expect(onLanguageChange).toHaveBeenCalledWith("id");
    langView.unmount();

    const onFontSizeChange = vi.fn();
    render(FontSizeSwitcher, {
      props: { value: "md", onChange: onFontSizeChange },
    });

    const sizeTrigger = screen.getByRole("combobox", { name: "Font Size" });
    expect(sizeTrigger).toHaveTextContent("Medium");

    await fireEvent.click(sizeTrigger);
    const smOption = await screen.findByRole("option", { name: "Small" });
    await fireEvent.pointerDown(smOption);
    await fireEvent.pointerUp(smOption);
    expect(onFontSizeChange).toHaveBeenCalledWith("sm");
  });
});
