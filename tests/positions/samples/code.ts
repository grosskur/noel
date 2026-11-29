// ts comment.  Two.
import { x } from "y";

function greet(name: string): string {
  const msg = "hello. " + name;
  if (name) {
    return `t ${name} u`;
  }
  return msg;
}

class C {
  m(a: number): number {
    return a + 1;
  }
}

export const z = greet("a");
