local M = {}

local count, name = 0, "a. b"

function M.add(a, b)
  if a > 0 then
    return a + b
  elseif b then
    count = count + 1
  end
  local t = { x = 1, y = { 2, 3 } }
  for i = 1, 2 do
    print(i, "s. t")
  end
  while a do a = nil end
  repeat b = b - 1 until b < 0
  return t, function() return 1 end
end

local function helper(x)
  return x{ 1 }, x"str", (x)
end

M.cb = function(f) return f(function(y) return y end) end

return M
