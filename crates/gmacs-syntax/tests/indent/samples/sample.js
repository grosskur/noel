// A sample for the JavaScript indentation rules in Prettier's style, which
// Biome shares. It is Prettier-clean.

import { readFile } from "node:fs/promises";

const LIMITS = {
  maximumNumberOfRetries: 5,
  delaysInMilliseconds: [
    100, 200, 400, 800, 1600, 3200, 6400, 12800, 25600, 51200,
  ],
};

export function describeScope(scope) {
  return scope.type === "feed"
    ? `feed:${scope.feedId} with a long description that does not fit`
    : scope.type === "label"
      ? `label:${scope.labelId} with a long description that does not fit either`
      : scope.type;
}

export async function retryState(state, response, renderedIds, examined) {
  const shouldRetry =
    response.status === 429 &&
    state.attempts < LIMITS.maximumNumberOfRetries &&
    !state.cancelled;
  const continuation = shouldRetry
    ? await encodeContinuation(state.secret, {
        ...state,
        renderedIds,
        examined,
      })
    : null;
  const retryAt =
    response.status === 429
      ? (parseRetryAfter(response.headers.get("retry-after")) ??
        Math.floor(Date.now() / 1000) + 3600)
      : null;
  if (
    (state.attempts > 0 && state.lastStatus === response.status) ||
    (state.attempts > 3 &&
      state.lastStatus >= 500 &&
      response.status >= 500 &&
      state.lastStatusWasAServerError &&
      response.status >= 500)
  ) {
    return { continuation, retryAt, giveUp: true };
  }
  return { continuation, retryAt, giveUp: false };
}

async function encodeContinuation(secret, value) {
  const text = await readFile(secret, "utf8");
  return text
    .split("\n")
    .map((line) => line.trim())
    .filter((line) => line.length > 0)
    .concat(JSON.stringify(value));
}

function parseRetryAfter(value) {
  switch (typeof value) {
    case "string":
      return Number.parseInt(value, 10);
    default:
      return undefined;
  }
}
