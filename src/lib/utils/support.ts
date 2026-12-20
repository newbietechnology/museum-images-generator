/**
 * Pure, stateless validation and formatting helpers for global error logging
 * and the Help & Support modal. Mirrors `src-tauri/src/model/support.rs`.
 */

export const MAX_SUPPORT_EMAIL_LEN = 254;
export const MAX_SUPPORT_DESCRIPTION_LEN = 4_000;
export const SUPPORT_IMAGE_EXTENSIONS = ["png", "jpg", "jpeg", "webp"] as const;

export interface SupportFormValidation {
  emailInvalid: boolean;
  descriptionRequired: boolean;
  isValid: boolean;
}

/**
 * Mirrors Rust `is_valid_email` (`local@domain.tld`, no whitespace/controls, `<= 254` chars).
 */
export function isValidSupportEmail(raw: string): boolean {
  const trimmed = raw.trim();
  if (trimmed.length === 0 || trimmed.length > MAX_SUPPORT_EMAIL_LEN) {
    return false;
  }

  for (let i = 0; i < trimmed.length; i += 1) {
    const code = trimmed.charCodeAt(i);
    if (code <= 0x20 || code === 0x7f) {
      return false;
    }
  }

  const parts = trimmed.split("@");
  if (parts.length !== 2) {
    return false;
  }

  const [local, domain] = parts;
  if (local.length === 0 || domain.length === 0) {
    return false;
  }

  if (
    !domain.includes(".") ||
    domain.startsWith(".") ||
    domain.endsWith(".")
  ) {
    return false;
  }

  return domain.split(".").every((label) => label.length > 0);
}

/**
 * Validates the Help & Support form fields before IPC submission.
 */
export function validateSupportForm(
  email: string,
  description: string,
): SupportFormValidation {
  const emailInvalid = !isValidSupportEmail(email);
  const trimmedDescription = description.trim();
  const descriptionRequired =
    trimmedDescription.length === 0 ||
    trimmedDescription.length > MAX_SUPPORT_DESCRIPTION_LEN;

  return {
    emailInvalid,
    descriptionRequired,
    isValid: !emailInvalid && !descriptionRequired,
  };
}

/**
 * Extracts a concise single-line diagnostic string from an unknown thrown value
 * or `PromiseRejectionEvent.reason` for `[FE]` logging.
 */
export function formatUnhandledErrorMessage(
  reason: unknown,
  fallback = "Unhandled frontend error",
): string {
  if (reason instanceof Error) {
    const name = reason.name.trim();
    const message = reason.message.trim();
    if (message.length > 0) {
      return name.length > 0 && name !== "Error"
        ? `${name}: ${message}`
        : message;
    }
    return name.length > 0 ? name : fallback;
  }

  if (typeof reason === "string") {
    const trimmed = reason.trim();
    return trimmed.length > 0 ? trimmed : fallback;
  }

  if (typeof reason === "object" && reason !== null) {
    if ("message" in reason && typeof reason.message === "string") {
      const trimmed = reason.message.trim();
      if (trimmed.length > 0) {
        return trimmed;
      }
    }
    try {
      const serialized = JSON.stringify(reason);
      if (serialized && serialized !== "{}") {
        return serialized;
      }
    } catch {
      // Ignore circular object serialization errors.
    }
  }

  return fallback;
}
