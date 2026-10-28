package main

/*
func inComment() {
type InComment struct{}
*/

var s = `
func inRaw() {
type InRaw int
`

func main() {
	type Local int
}
type	Tabbed int
type ( )
type
func  {
func(x int) {
func f() { return }
func g() {}  // trailing {
type Ünï int
func Ünï() {
}
