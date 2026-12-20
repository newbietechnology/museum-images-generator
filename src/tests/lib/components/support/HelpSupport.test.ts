import { fireEvent, render, screen, waitFor } from "@testing-library/svelte";
import { beforeEach, describe, expect, it, vi } from "vitest";
import HelpFab from "$lib/components/support/HelpFab.svelte";
import * as m from "$lib/paraglide/messages";
import { settingsStore } from "$lib/stores";
import {
  mockInvoke,
  mockIsTauri,
  mockOpenDialog,
} from "../../../tauri-mocks";

vi.mock("$app/state", () => ({
  page: {
    url: new URL("http://localhost/compress"),
  },
}));

describe("HelpFab & HelpModal", () => {
  beforeEach(() => {
    settingsStore.reset();
    mockIsTauri.mockReturnValue(true);
  });

  it("opens the support dialog from the floating action button and validates inputs", async () => {
    render(HelpFab);

    const fab = screen.getByRole("button", {
      name: m.common_help_fab_aria(),
    });
    await fireEvent.click(fab);

    expect(
      await screen.findByRole("heading", {
        name: m.common_help_modal_title(),
      }),
    ).toBeInTheDocument();

    const includeLogCheckbox = screen.getByLabelText<HTMLInputElement>(
      m.common_help_include_log_label(),
    );
    expect(includeLogCheckbox.checked).toBe(true);

    await fireEvent.click(
      screen.getByRole("button", { name: m.common_help_submit_action() }),
    );

    expect(
      screen.getByText(m.common_help_email_invalid()),
    ).toBeInTheDocument();
    expect(
      screen.getByText(m.common_help_description_required()),
    ).toBeInTheDocument();
    expect(mockInvoke).not.toHaveBeenCalled();
  });

  it("attaches and clears a screenshot, submits a ticket, and renders mock success feedback", async () => {
    mockOpenDialog.mockResolvedValueOnce("C:\\Users\\curator\\bug-shot.png");
    mockInvoke.mockResolvedValueOnce({
      ticketId: "MOCK-2026-0001",
      mode: "mock",
    });

    render(HelpFab);
    await fireEvent.click(
      screen.getByRole("button", { name: m.common_help_fab_aria() }),
    );

    await fireEvent.input(screen.getByLabelText(m.common_help_email_label()), {
      target: { value: "curator@museum.org" },
    });
    await fireEvent.input(
      screen.getByLabelText(m.common_help_description_label()),
      {
        target: { value: "Preview zoom stalled on large TIFF." },
      },
    );

    await fireEvent.click(
      screen.getByRole("button", { name: m.common_help_screenshot_pick() }),
    );
    expect(await screen.findByText("bug-shot.png")).toBeInTheDocument();

    await fireEvent.click(
      screen.getByRole("button", { name: m.common_help_submit_action() }),
    );

    await waitFor(() => {
      expect(mockInvoke).toHaveBeenCalledWith("submit_support_ticket", {
        request: {
          email: "curator@museum.org",
          description: "Preview zoom stalled on large TIFF.",
          imagePath: "C:\\Users\\curator\\bug-shot.png",
          activeRoute: "/compress",
          includeLog: true,
          activeLanguage: "en",
          activeTheme: "system",
          activeProfile: "auto",
        },
      });
    });

    expect(
      await screen.findByText(m.common_help_success_title()),
    ).toBeInTheDocument();
    expect(
      screen.getByText(
        m.common_help_success_body({ ticketId: "MOCK-2026-0001" }),
      ),
    ).toBeInTheDocument();
    expect(
      screen.getByText(m.common_help_success_mock_note()),
    ).toBeInTheDocument();
  });

  it("displays a localized error alert when submit_support_ticket fails", async () => {
    mockInvoke
      .mockRejectedValueOnce({
        code: "ErrSupportSubmit",
        details: "HTTP 503",
      })
      .mockResolvedValueOnce(undefined);

    render(HelpFab);
    await fireEvent.click(
      screen.getByRole("button", { name: m.common_help_fab_aria() }),
    );

    await fireEvent.input(screen.getByLabelText(m.common_help_email_label()), {
      target: { value: "curator@museum.org" },
    });
    await fireEvent.input(
      screen.getByLabelText(m.common_help_description_label()),
      {
        target: { value: "Server unreachable." },
      },
    );

    await fireEvent.click(
      screen.getByRole("button", { name: m.common_help_submit_action() }),
    );

    expect(
      await screen.findByText(m.common_help_error_title()),
    ).toBeInTheDocument();
    expect(
      screen.getByText(m.errors_support_submit_message()),
    ).toBeInTheDocument();
  });
});
