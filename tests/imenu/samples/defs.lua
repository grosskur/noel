-- What lua-ts-mode's index lists: requires, declarations and the
-- functions that have a name.
local json = require("json")
local a, b = require "a.b", 2
require("side.effect")
local util = require(name)
z = require('zmod')

local x = 1
local y
local p, q = 1, 2
local M = {}

function M.f(a)
    local inner = 3
    local function nested() end
    return require("late")
end

function M:method() end
local function g() end
function h() end
local k = function() end
M.assigned = function() end

local t = {
    name = "x",
    run = function() end,
    [1] = function() end,
    function() end,
    sub = { deep = function() local v = 1 end },
}

global counter = 0
global <const> limit
global function reset() end
global *

foo(require("arg"), other.require("no"))
print(require)
return { go = function() end }
