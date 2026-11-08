// A tiny router for the dashboard's pages.
import { parse as parseQuery } from "./query.js";
import * as log from "./log.js";

const ROUTE_LIMIT = 64;
const routes = [];

/**
 * Registers a page under a path.
 * @param {string} path the path, with :params
 * @param {Function} render what draws the page
 * @returns {number} how many routes there are
 */
export function route(path, render = () => null) {
  if (routes.length >= ROUTE_LIMIT) {
    throw new Error(`too many routes: ${routes.length}`);
  }
  const pattern = new RegExp("^" + path.replace(/:\w+/g, "([^/]+)") + "$");
  routes.push({ path, pattern, render });
  return routes.length;
}

export class Router {
  #current = null;

  constructor(root, { fallback = "/" } = {}) {
    this.root = root;
    this.fallback = fallback;
  }

  get current() {
    return this.#current;
  }

  /** Shows the page for a location. */
  async go(location) {
    const [path, query] = location.split("?");
    for (const r of routes) {
      const m = r.pattern.exec(path);
      if (m) {
        this.#current = r;
        await r.render(this.root, m.slice(1), parseQuery(query ?? ""));
        return true;
      }
    }
    log.warn("no route for %s", path);
    return path !== this.fallback && this.go(this.fallback);
  }
}

Router.prototype.reload = function reload() {
  return this.go(window.location.pathname);
};

let started = false;
export default function start(root) {
  started = true;
  return new Router(root);
}
