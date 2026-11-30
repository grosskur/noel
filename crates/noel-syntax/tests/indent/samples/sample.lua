-- Indented as the oracle Emacs's lua-ts-mode leaves it (`indent-region`),
-- its quirks included: see crates/noel-syntax/src/indent/lua.rs.
local M = {}

local defaults = {
    name = "tally",
    nested = {
        1,
        2,
    },
    run = function(a)
        return a
    end,
}

  -- A comment outside every statement stays where it is.
--[[ So do a long comment's
       later lines. ]]
local banner = [[
  and a long string's
]]

function M.new(name,
               limit)
    local self = setmetatable({}, { __index = M })
    -- A comment in a block goes with its statements.
    self.name = name
    self.limit = limit or
        defaults.limit or
        10
    return self
end

function M:add(word, n)
    if not word then
        return nil
    elseif n and
        n > self.limit then
        error("too many")
    else
        for i = 1, n or 1 do
            self.counts[word] = (self.counts[word] or 0) + 1
        end
    end
    while n do
        n = nil
    end
    repeat
        n = (n or 0) + 1
    until n > 2
    do
        local t = {}
        t[1] = n
    end
    return self
end

-- What a function passed as an argument holds is a level in from its
-- `function`, and its `end` lines up with that.
M.each(function(word)
           print(word)
       end)

M.later(10, function()
                M.flush()
            end)

local value = (function()
                   return 1
               end)()

-- A table that is the last of several arguments, and one that isn't.
M.configure("fast", {
    depth = 2,
})
M.merge({
            depth = 3,
        }, defaults)

-- Arguments on lines of their own; one that starts with `a.b` lines up
-- with the call, as the mode's rule for `do` takes it.
M.report(
    "total",
    value,
defaults.name
)

local total = value +
    defaults.nested[1] +
    defaults.nested[2]

total = M.new("a", 1)
    :add("x")
    :add("y")

for i = 1, 2 do
    for j = 1, 2 do
        print(i, j)
end end

return M
