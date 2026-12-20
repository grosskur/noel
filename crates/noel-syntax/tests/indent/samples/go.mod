// Formatted as `go mod edit -fmt` formats go.mod files.
module example.com/service

go 1.24.0

toolchain go1.24.1

godebug (
	default=go1.21
	panicnil=1
)

require (
	// Core dependencies.
	golang.org/x/sync v0.10.0
	golang.org/x/sys v0.28.0 // indirect
)

exclude (
	example.com/broken v0.1.0
)

replace (
	example.com/legacy => ../legacy
	example.com/old v1.0.0 => example.com/new v1.1.0
)

retract (
	v0.0.1 // accidental tag
	[v0.1.0, v0.1.9]
)
