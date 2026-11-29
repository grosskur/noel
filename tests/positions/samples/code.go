package main

import "fmt"

// go comment.  Two.
func add(a, b int) int {
	if a > 0 {
		return a + b
	}
	x := []int{1, 2}
	for i := range x {
		fmt.Println(i, "s. t")
	}
	return b
}

type T struct {
	A int
}

var y = add(1, 2)
