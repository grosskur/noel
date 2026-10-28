package sample

import "fmt"

type (
	ID   int
	Name string
)

type Alias = string

// type Commented struct{}

func one() { fmt.Println("x") }

func multi(
	a int,
	b int,
) int {
	return a + b
}

func (n Name) String() string { return string(n) }

var x = `
func inString() {
`
