import type { ServerError } from "./error.ts";
import type { Reporter, Trouble } from "./sender.ts";

/** Where events wait between being recorded and being accepted by the server. */
export type Buffering =
  | {
      /**
       * A directory the SDK owns. It writes `{service_id}.db` inside it, and an
       * outage or a crash delays delivery rather than losing it — the guarantee
       * the whole design exists for.
       */
      kind: "durable";
      dir: string;
    }
  | {
      /**
       * No file on disk.
       *
       * **Unsent events die with the process.** Anything not yet accepted by
       * the server when the process ends is gone: not delayed, gone. That
       * includes everything produced during an outage, and everything still in
       * flight at a crash.
       *
       * This is here because an application may genuinely not be allowed to
       * write beside itself — a read-only container, a function runtime. It is
       * not the default, and it should not be chosen to avoid thinking about
       * where the file goes.
       */
      kind: "inMemory";
    };

/**
 * Everything the SDK needs to send as one service.
 *
 * Passed in, never read from a file. An application already has its own
 * configuration story — environment, a secrets manager, its own config file —
 * and an SDK that went looking for `~/.config/raqeebah/config.toml` would be
 * competing with it. The CLI reads that file because the CLI is what writes it.
 */
export interface Config {
  /** Base URL of the Raqeebah server, e.g. `https://logs.internal:3000`. */
  server: string;
  /** From the dashboard, when the service was registered. */
  serviceId: string;
  /** The `rqb_…` key shown once at registration. */
  apiKey: string;
  /** Where unsent events wait. Defaults to `{ kind: "durable", dir: ".raqeebah" }`. */
  buffer?: Buffering;
  /**
   * Where delivery problems are reported. Defaults to {@link DefaultReporter},
   * which writes to stderr.
   */
  reporter?: Reporter;
}

export const DEFAULT_BUFFERING: Buffering = {
  kind: "durable",
  dir: ".raqeebah",
};

/**
 * The reporter used when the caller supplies none.
 *
 * Delivery problems go to stderr — rude for a library, and deliberately so: the
 * alternative is silence, and a service that has quietly stopped being monitored
 * is worse than one that printed a line about it. An application with its own
 * operational channel supplies a {@link Reporter} instead.
 *
 * Rust's default routes through `tracing` when that feature is on. Node has no
 * equivalent ambient facade — pino and winston are both explicit choices an
 * application makes — so there is nothing to route through, and stderr is the
 * only destination that exists without asking.
 */
export class DefaultReporter implements Reporter {
  bufferFailed(message: string): void {
    console.error(
      `raqeebah: the event buffer failed (${message}); nothing further will be recorded.`,
    );
  }

  discarded(error: ServerError): void {
    console.error(
      `raqeebah: the server rejected one event and it was dropped: ${error.message}`,
    );
  }

  evicted(count: number): void {
    console.error(
      `raqeebah: ${count} buffered event(s) were too old or too many to keep, ` +
        "and were discarded.",
    );
  }

  failing(trouble: Trouble, message: string): void {
    console.error(
      trouble === "throttled"
        ? `raqeebah: the server is rate limiting this service (${message}); ` +
            "events are being buffered and will be delivered as it allows."
        : `raqeebah: cannot reach the server (${message}); events are being buffered.`,
    );
  }

  recovered(): void {
    console.error("raqeebah: buffered events are being delivered again.");
  }

  fatal(error: ServerError): void {
    console.error(
      `raqeebah: the server rejected this service's credentials (${error.message}). ` +
        "Nothing further will be sent, and the buffered events are kept.",
    );
  }

  flushTimeout(timeoutMs: number): void {
    console.error(
      `raqeebah: ${timeoutMs}ms flush timeout reached; unsent events stay buffered.`,
    );
  }
}
