var named = function realName(a) {
  return a;
};

describe("suite", function () {
  it("works", function () {});
});

(function () {
  var hidden = 1;
})();

var deep = {
  level: {
    fn: function () {},
  },
  other: 1,
};

function Animal(name) {
  this.name = name;
}

Animal.prototype.speak = function () {
  return this.name;
};

Animal.prototype = {
  walk: function () {},
};

module.exports = function () {};

exports.helper = function helper() {};

plainAssign = function () {};

a.b.c = function () {};

var obj = {
  arrow: () => 1,
  method() {},
};

if (true) {
  function inIf() {}
}

for (;;) {
  var looped = function () {};
}

function Ctor() {}
Ctor.prototype = {
  m1: function () {},
};
Ctor.prototype.m2 = function () {};

var lone = {
  prototype: { m3: function () {} },
};
