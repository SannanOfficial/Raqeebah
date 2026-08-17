/**
 * Capturing an application on `winston`.
 *
 * ```text
 * node examples/winston-hook.ts
 * ```
 *
 * The same idea as the pino hook, for the other of the two loggers most Node
 * services are already on. The difference that matters: winston allows many
 * transports, so this one composes beside the application's own — where Rust's
 * `log` hook has to capture *without* printing, because `log` permits exactly
 * one logger per process.
 */

import winston from "winston";

import { Raqeebah } from "../src/index.ts";
import { RaqeebahTransport } from "../src/hooks/winston.ts";
import { config } from "./common.ts";

const raqeebah = await Raqeebah.connect(config());

const logger = winston.createLogger({
  level: "info",
  format: winston.format.json(),
  transports: [
    // The application's own output, untouched.
    new winston.transports.Console(),

    // Raqeebah beside it. `level` is winston's own filter, and honouring it here
    // means this transport never disagrees with what the rest of the process
    // thinks the level is.
    new RaqeebahTransport(raqeebah, { level: "info" }),
  ],
});

// `level` and every extra field are kept as metadata beside the message.
logger.info("gathered yesterday's rows", { rows: 18_204, source: "ledger" });
logger.warn("the billing API took 2400ms", { retries: 3 });
logger.debug("this one is below the level and never arrives");

console.log(`captured against run ${raqeebah.runId}`);

// Winston's transports are streams and its `log` cannot await a commit, so the
// hook records and returns. This is where the wait happens, and where the
// outcome is something you can see.
await raqeebah.shutdown(5_000);
