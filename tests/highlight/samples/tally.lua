#!/usr/bin/env lua
-- Counts words in files, to show Lua's syntax.
--- A doc comment, with three dashes.
--[[ A block comment
     over two lines. ]]
--[==[ Another, with a level: ]] doesn't end it. ]==]

local json = require("json")
local util = require "tally.util"

local M = {}
M.VERSION = "1.4.2"

local LIMIT <const> = 0x7fff
local scale, ratio = 1.5e3, .25
local banner = [[
Tally:
  one line per file]]
local quoted = 'it\'s "quoted"\tand \u{48}\x49\z
                continued'

-- A named function, a method and a field that is one.
function M.new(name, ...)
    local self = setmetatable({}, { __index = M })
    self.name, self.counts = name, {}
    self.extra = select("#", ...) > 0 and { ... } or nil
    return self
end

function M:add(word, n)
    n = n or 1
    local seen = self.counts[word]
    if seen == nil then
        self.counts[word] = n
    elseif seen + n > LIMIT then
        error(string.format("too many of %q", word), 2)
    else
        self.counts[word] = seen + n
    end
    return self
end

M.reset = function(self)
    for word in pairs(self.counts) do
        self.counts[word] = nil
    end
end

local function read_words(path)
    local file <close> = assert(io.open(path, "r"))
    local words = {}
    for line in file:lines() do
        for word in line:gmatch("%a+") do
            words[#words + 1] = word:lower()
        end
    end
    return words
end

local handlers = {
    count = function(tally, path)
        for _, word in ipairs(read_words(path)) do
            tally:add(word)
        end
    end,
    ["dump"] = function(tally)
        print(json.encode(tally.counts))
    end,
    quiet = false,
}

function M.run(args)
    local tally = M.new("words", table.unpack(args))
    local i, total = 1, 0
    while i <= #args do
        local path = args[i]
        if path == "--" then
            goto done
        elseif not util.exists(path) then
            io.stderr:write(path .. ": no such file\n")
        else
            handlers.count(tally, path)
            total = total + 1
        end
        i = i + 1
    end
    ::done::
    repeat
        total = total - 1
    until total <= 0 or true
    for k = 10, 1, -3 do
        scale = scale // 2 ~ k
    end
    do
        local ok, err = pcall(handlers.dump, tally)
        if not ok then warn(err) end
    end
    return tally, banner .. quoted, ratio ~= 0
end

-- Lua 5.5 declares its globals; `global` is still a name elsewhere.
global <const> print, pairs
global tally_total = 0
global function tally_reset()
    tally_total = 0
end
global *
local scopes = { global = tally_total, ["local"] = 1 }
scopes.global = M.run

return M
