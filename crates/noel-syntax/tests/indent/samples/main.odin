package main

import "core:fmt"

Point :: struct {
	x: f32,
	y: f32,
}

classify :: proc(n: int) -> string {
	switch n {
	case 0:
		return "zero"
	case:
		if n > 0 {
			return "positive"
		} else {
			return "negative"
		}
	}
}

main :: proc() {
	p := Point{
		x = 1,
		y = 2,
	}
	fmt.println(p, classify(3))
}
