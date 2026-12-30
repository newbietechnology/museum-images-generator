import { render, screen } from "@testing-library/svelte";
import { beforeEach, describe, expect, it } from "vitest";
import ThumbnailTosNotice from "$lib/components/thumbnail/ThumbnailTosNotice.svelte";
import * as m from "$lib/paraglide/messages";
import { setLocale } from "$lib/paraglide/runtime";

describe("ThumbnailTosNotice", () => {
  beforeEach(() => {
    void setLocale("en", { reload: false });
  });

  it("renders creator-use ToS disclaimer with note semantics in English", () => {
    render(ThumbnailTosNotice);

    const note = screen.getByRole("note");
    expect(note).toHaveTextContent(m.tools_thumbnail_disclaimer_hint());
  });

  it("renders localized Bahasa Indonesia copy when locale is switched", () => {
    void setLocale("id", { reload: false });
    render(ThumbnailTosNotice);

    const note = screen.getByRole("note");
    expect(note).toHaveTextContent(m.tools_thumbnail_disclaimer_hint());
  });
});
