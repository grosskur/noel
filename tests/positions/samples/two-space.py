def f(a):
  if a:
    return 1
  for i in a:
    if i:
      continue
    print(i)
  return 2

x = f([1])
