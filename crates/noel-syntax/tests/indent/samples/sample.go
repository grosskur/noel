// Package sample exercises the Go indentation rules. It is gofmt-clean.
package sample

import (
	"errors"
	"fmt"
	"strings"
)

const (
	small = 1
	large = 1 << 20
)

var (
	errEmpty = errors.New("empty")
	names    = map[string]int{
		"one": 1,
		"two": 2,
	}
)

/*
 * A block comment whose lines start with stars.
 */

/* A block comment
   without stars keeps its lines as they are. */

// Shape has an area.
type Shape interface {
	Area() float64
	// Name is a comment inside an interface.
	Name() string
}

type point struct {
	x, y int
	tag  string `json:"tag"`
}

type pair[K comparable, V any] struct {
	key   K
	value V
}

func (p *point) Area() float64 { return 0 }

func newPoint(x int,
	y int) *point {
	return &point{x: x, y: y}
}

func longSignature(
	first string,
	second int,
) (string, error) {
	if first == "" ||
		second < 0 {
		return "", errEmpty
	}
	return fmt.Sprintf("%s-%d",
		first,
		second), nil
}

func control(xs []int, ch chan int) int {
	total := 0
	for i, x := range xs {
		switch {
		case x < 0:
			continue
		// A comment lined up with the next case.
		case x == 0,
			x == 1:
			total++
			// A comment lined up with the statements before.
		default:
			total += x
		}
		if i > 10 {
			break
		} else if i > 5 {
			total--
		} else {
			total++
		}
	}
outer:
	for {
		select {
		case v := <-ch:
			if v == 0 {
				break outer
			}
		default:
			break outer
		}
	}
	var s Shape
	switch v := s.(type) {
	case *point:
		_ = v
	}
	return total
}

func literals() []pair[string, int] {
	ps := []pair[string, int]{
		{key: "a", value: 1},
		{
			key:   "b",
			value: 2,
		},
	}
	matrix := [][]int{
		{1, 2},
		{3, 4},
	}
	_ = matrix
	return ps
}

func closures(done chan struct{}) {
	go func() {
		defer close(done)
		fmt.Println("in goroutine")
	}()
	apply(1, 2,
		3, func(n int) int {
			return n * 2
		})
	apply(1, 2, 3, func(n int) int {
		return n + 1
	})
	{
		scoped := 1
		_ = scoped
	}
}

func apply(a, b, c int, f func(int) int) int {
	return f(a) +
		f(b) +
		f(c)
}

func chains(sb *strings.Builder) string {
	sb.WriteString(
		strings.Repeat("x", 3),
	)
	result := strings.NewReplacer("a", "b").
		Replace(sb.String())
	query := `
SELECT *
  FROM t
`
	return result + query
}
