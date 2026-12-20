import { describe, expect, it } from "vitest";
import {
  MAX_SUPPORT_DESCRIPTION_LEN,
  MAX_SUPPORT_EMAIL_LEN,
  formatUnhandledErrorMessage,
  isValidSupportEmail,
  validateSupportForm,
} from "$lib/utils/support";

describe("support utils — email & form validation", () => {
  it("accepts standard email addresses and trims outer whitespace", () => {
    expect(isValidSupportEmail("curator@museum.org")).toBe(true);
    expect(isValidSupportEmail("  user.name+tag@sub.example.co.id  ")).toBe(
      true,
    );
  });

  it("rejects malformed, whitespace-containing, or oversized emails", () => {
    expect(isValidSupportEmail("")).toBe(false);
    expect(isValidSupportEmail("   ")).toBe(false);
    expect(isValidSupportEmail("missing-at.com")).toBe(false);
    expect(isValidSupportEmail("@museum.org")).toBe(false);
    expect(isValidSupportEmail("user@")).toBe(false);
    expect(isValidSupportEmail("user@localhost")).toBe(false);
    expect(isValidSupportEmail("user@.museum.org")).toBe(false);
    expect(isValidSupportEmail("user@museum.org.")).toBe(false);
    expect(isValidSupportEmail("user@museum..org")).toBe(false);
    expect(isValidSupportEmail("a@b@c.com")).toBe(false);
    expect(isValidSupportEmail("user name@museum.org")).toBe(false);

    const tooLong = `${"a".repeat(MAX_SUPPORT_EMAIL_LEN)}@b.co`;
    expect(isValidSupportEmail(tooLong)).toBe(false);
  });

  it("validates both email and description bounds", () => {
    expect(validateSupportForm("", "")).toEqual({
      emailInvalid: true,
      descriptionRequired: true,
      isValid: false,
    });

    expect(
      validateSupportForm("curator@museum.org", "Export failed on PNG."),
    ).toEqual({
      emailInvalid: false,
      descriptionRequired: false,
      isValid: true,
    });

    expect(
      validateSupportForm(
        "curator@museum.org",
        "x".repeat(MAX_SUPPORT_DESCRIPTION_LEN + 1),
      ),
    ).toEqual({
      emailInvalid: false,
      descriptionRequired: true,
      isValid: false,
    });
  });
});

describe("support utils — formatUnhandledErrorMessage", () => {
  it("formats Error instances, strings, objects, and fallbacks cleanly", () => {
    expect(formatUnhandledErrorMessage(new TypeError("Null ref"))).toBe(
      "TypeError: Null ref",
    );
    expect(formatUnhandledErrorMessage(new Error("Plain boom"))).toBe(
      "Plain boom",
    );
    expect(formatUnhandledErrorMessage("  Network timeout  ")).toBe(
      "Network timeout",
    );
    expect(formatUnhandledErrorMessage({ message: "IPC rejected" })).toBe(
      "IPC rejected",
    );
    expect(formatUnhandledErrorMessage(null, "Fallback msg")).toBe(
      "Fallback msg",
    );
  });
});
