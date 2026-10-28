export function exported() {}
export default function () {}
export default function named_default() {}
export const arrow = () => {};
export async function asyncExported() {}
async function plainAsync() {}
function* gen() {}
function *gen2() {}
module.exports = function () {};
exports.foo = function () {};
module.exports.bar = function () {};
var a = function () {
  function nested() {}
  var inner = function () {};
};
const obj = {
  method() {},
  prop: function () {},
  'quoted': function () {},
  arrowProp: () => {},
};
class K {
  constructor() {}
  m() {}
  static s() {}
}
(function () {
  function inIife() {}
})();
foo(function () {});
foo(function cbNamed() {});
if (x) { function inIf() {} }
var b = function named_expr() {};
var c = async function () {};
X.prototype.m = function () {};
Y.prototype = {
  a: function () {},
  b: 1,
};
function Y() {}
var d = 1, e = function () {};
const f = function () {}, g = function () {};
// function commented() {}
var s = "function inString() {}";
function last() {}
