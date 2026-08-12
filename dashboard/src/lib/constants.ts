/**
 * Limits the server enforces, mirrored here so the UI can say so before a
 * request is made rather than after it is rejected.
 *
 * These deliberately live outside the `"use server"` action modules. Such a
 * module may export *only* async functions — a single exported constant makes
 * the bundler drop every export in the file, which fails the production build
 * with "the module has no exports at all" while dev carries on happily.
 *
 * Source: `crates/server/src/users.rs` and `routes/query.rs`.
 */

/** `users::MIN_PASSWORD_LENGTH`. */
export const MIN_PASSWORD_LENGTH = 12;

/** `query::MIN_SEARCH_LENGTH` — shorter terms are rejected outright. */
export const MIN_SEARCH_LENGTH = 3;

/** `query::MAX_LIMIT`; the server clamps rather than erroring. */
export const MAX_LIMIT = 500;
export const DEFAULT_LIMIT = 100;
