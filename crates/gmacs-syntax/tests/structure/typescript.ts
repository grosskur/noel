// Greeter greets.
class Greeter {
  greeting: string;

  constructor(message: string) {
    this.greeting = message;
  }

  greet(): string {
    return `Hello, ${this.greeting}(`;
  }
}

interface Shape {
  area(): number;
}

function make(xs: number[]): Greeter {
  const s = '(' + "]";
  return new Greeter(s + xs.map((x) => x * 2).join(","));
}
