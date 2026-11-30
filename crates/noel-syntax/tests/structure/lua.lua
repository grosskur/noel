-- Tools (and tests).
local M = { name = "a (b", [1] = 'it''s', sub = { x = 1 } }
local s = { [[long string]], "q\"uote" } -- trailing ]
local t = { 1, --[[ a block (
  comment [[ ]] 2 }

function M.run(a, b, ...)
  if a and (b or not a) then
    return M.name:upper(), #b, a[1].c
  elseif b then
    for i = 1, 10 do print(i) end
  else
    while a do a = nil end
  end
  repeat b = b - 1 until b < 0
  do local t = { function() return 1 end } end
end

local function helper(x)
  return x{ 1, 2 }, x"str", (x)
end

M.cb = function(f) return f(function(y) return y end) end

return M
