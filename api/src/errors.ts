/**
 * Error classes thrown by the library.
 * @module errors
 */

/** Base class for every error thrown by this library. */
export class AnimeLibError extends Error {
  /**
   * @param message Human readable description.
   * @param options Standard `ErrorOptions` (use `cause` to chain).
   */
  constructor(message: string, options?: ErrorOptions) {
    super(message, options);
    this.name = new.target.name;
  }
}

/** Server answered with a non-2xx status. */
export class ApiError extends AnimeLibError {
  /**
   * @param message Message (server toast text when available).
   * @param status HTTP status code.
   * @param url Requested URL.
   * @param body Parsed (or raw text) response body.
   */
  constructor(
    message: string,
    public readonly status: number,
    public readonly url: string,
    public readonly body: unknown,
  ) {
    super(message);
  }
}

/** 401 — missing/expired token and refresh failed or is impossible. */
export class AuthError extends ApiError {}

/** 422 — invalid query/body parameters. */
export class ValidationError extends ApiError {
  /** Map `field -> messages`. */
  get fields(): Record<string, string[]> {
    const b = this.body as { data?: Record<string, string[]> } | undefined;
    return b?.data ?? {};
  }
}

/** DDoS-Guard rejected the request (HTML 403). Usually an unusual User-Agent or request flood. */
export class BlockedError extends ApiError {}

/** Network-level failure (DNS, timeout, aborted). */
export class NetworkError extends AnimeLibError {}
