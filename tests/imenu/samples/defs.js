import { x } from "./x.js";

function plain(a) {
  return a;
}

const arrow = (a) => a + 1;

let assigned = function (b) {
  return b;
};

async function later() {
  await x;
}

function* gen() {
  yield 1;
}

class Shape {
  constructor(n) {
    this.n = n;
  }

  area() {
    return 0;
  }

  static make() {
    return new Shape(1);
  }
}

class Square extends Shape {
  area() {
    return this.n * this.n;
  }
}

const api = {
  get(path) {
    return path;
  },
  put: function (path) {
    return path;
  },
};

export function exported() {}

export default function () {}

Shape.prototype.perimeter = function () {
  return 0;
};

function outer() {
  function inner() {}
  return inner;
}
