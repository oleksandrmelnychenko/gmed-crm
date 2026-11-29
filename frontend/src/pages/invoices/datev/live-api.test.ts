import { describe, expect, it } from "vitest";
import { ApiRequestError } from "@/lib/api";
import { datevRedirects, defaultRedirect, redirectOptions, safeAuthorizationUrl, sameSite } from "./live-api";
import { liveDe, liveError, liveRu } from "./live-text";
describe("DATEV authorization navigation", () => {
  it("allows only the official authorization endpoints and throws a coded ApiRequestError otherwise", () => {
    expect(safeAuthorizationUrl("https://login.datev.de/openidsandbox/authorize?state=test")).toContain("openidsandbox");
    for (const url of ["https://login.datev.de.evil.test/openid/authorize", "javascript:alert(1)", "https://evil.test", "https://user:secret@login.datev.de/openid/authorize", "not a url"]) {
      let caught: unknown;
      try {
        safeAuthorizationUrl(url);
      } catch (error) {
        caught = error;
      }
      expect(caught).toBeInstanceOf(ApiRequestError);
      expect((caught as ApiRequestError).code).toBe("datev_authorization_url_invalid");
    }
  });
});
describe("DATEV error localization", () => {
  it("localizes disconnect_first, identity_invalid, code_invalid and authorization_url_invalid in RU and DE", () => {
    for (const code of ["datev_disconnect_first", "datev_identity_invalid", "datev_code_invalid", "datev_authorization_url_invalid"]) {
      expect(liveError(code, false)).not.toBe(liveRu.genericError);
      expect(liveError(code, true)).not.toBe(liveDe.genericError);
    }
  });
});
describe("DATEV redirect URL", () => {
  it("defaults to the GMed consoles, never to localhost", () => {
    expect(defaultRedirect("http://localhost:5173", "sandbox")).toBe(datevRedirects.dev);
    expect(defaultRedirect("http://localhost:5173", "production")).toBe(datevRedirects.production);
    expect(defaultRedirect("https://console.gmed-health.com", "sandbox")).toBe(datevRedirects.production);
    expect(redirectOptions).toEqual([datevRedirects.dev, datevRedirects.production]);
  });
  it("allows sign-in only from the site DATEV returns to", () => {
    expect(sameSite(datevRedirects.dev, "https://console-dev.gmed-health.com")).toBe(true);
    expect(sameSite(datevRedirects.dev, "http://localhost:5173")).toBe(false);
    expect(sameSite(datevRedirects.production, "https://console.gmed-health.com.evil.test")).toBe(false);
  });
});
