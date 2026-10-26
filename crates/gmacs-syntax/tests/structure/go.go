package main

import "fmt"

// add returns the sum
// of a and b.
func add(a, b int) int {
	return a + b
}

type point struct{ x, y int }

func (p *point) String() string {
	s := fmt.Sprintf("(%d, %d", p.x, p.y) // ( in a comment
	return s + ")" + `]` + string('(')
}

/* A block comment: { */
func main() {
	xs := []int{1, 2, 3}
	f := func(x int) int { return x * 2 }
	fmt.Println(add(xs[0], f(xs[1])), "héllo")
}
