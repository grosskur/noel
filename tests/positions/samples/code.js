// js comment.  Two.
function greet(name) {
  const msg = "hello. " + name;
  for (const c of name) {
    console.log(c);
  }
  return msg;
}

const z = greet("a");
