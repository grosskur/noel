// Copyright 2026 The Authors.
module example.com/inventory

go 1.24.0

toolchain go1.24.1

godebug default=go1.21

require (
	github.com/google/uuid v1.6.0
	golang.org/x/sync v0.10.0 // indirect
)

replace example.com/legacy => ../legacy

retract [v1.0.0, v1.0.3] // Published by mistake.

tool golang.org/x/tools/cmd/stringer
