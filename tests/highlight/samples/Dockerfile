# syntax=docker/dockerfile:1
ARG GO_VERSION=1.24
FROM --platform=$BUILDPLATFORM golang:${GO_VERSION} AS build
WORKDIR /src
ENV CGO_ENABLED=0 \
    GOFLAGS="-trimpath"
RUN --mount=type=cache,target=/root/.cache/go-build \
    go build -o /out/app ./cmd/app
COPY <<EOF /etc/app.conf
port = 8080
EOF

FROM gcr.io/distroless/static:nonroot
COPY --from=build --chmod=755 /out/app /app
EXPOSE 8080/tcp
USER nonroot:nonroot
HEALTHCHECK --interval=30s CMD ["/app", "health"]
ENTRYPOINT ["/app"]
