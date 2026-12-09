#!/usr/bin/env swift
// A small HTTP router, to show Swift's syntax.
import Foundation

/// Supported HTTP methods.
public enum HTTPMethod: String, Sendable {
    case get = "GET"
    case post = "POST"
    case custom(String)
}

/// Errors thrown while dispatching a request.
public enum RouterError: Error {
    case notFound(path: String)
    case unauthorized
}

/**
 A protocol for route handlers.
 /* Nested block comments are valid in Swift. */
 */
public protocol RouteHandler: Sendable {
    associatedtype Output: Sendable
    func handle(_ request: Request) async throws -> Output
}

public struct Request: Sendable {
    public let method: HTTPMethod
    public let path: String
    public var headers: [String: String] = [:]

    public var isSecure: Bool {
        get { headers["X-Proto"] == "https" }
        set { headers["X-Proto"] = newValue ? "https" : "http" }
    }

    public subscript(header name: String) -> String? {
        headers[name]
    }
}

public typealias HandlerBox = @Sendable (Request) async throws -> String

@MainActor
public final class Metrics {
    private var hits: Int = 0 {
        willSet { print("updating \(newValue)") }
        didSet { if hits > 1_000 { hits = 0 } }
    }

    public init?(initial: Int = 0) {
        guard initial >= 0 else { return nil }
        self.hits = initial
    }

    deinit {
        hits = 0
    }

    public func record() {
        hits += 1
    }
}

/// Concurrent route table.
public actor Router<State: Sendable> where State: Equatable {
    private var routes: [String: HandlerBox] = [:]
    private let state: State

    public init(state: State) {
        self.state = state
    }

    public func register(
        _ path: String,
        handler: @escaping HandlerBox
    ) {
        routes[path] = handler
    }

    @available(macOS 14, *)
    public func dispatch(_ request: Request) async throws -> String {
        defer { _ = self.state }
        guard let handler = routes[request.path] else {
            throw RouterError.notFound(path: request.path)
        }
        return try await handler(request)
    }
}

extension Router {
    func describe(_ method: HTTPMethod) -> String {
        switch method {
        case .get:
            return "read\t\"\(method.rawValue)\""
        case .post:
            let pattern = #/[a-z0-9\-]+/#
            _ = pattern
            return #"raw string with \#(method.rawValue) and \n"#
        case .custom(let verb) where !verb.isEmpty:
            return """
                Custom method: \(verb)
                // not a comment inside a multiline string
                """
        default:
            return "unknown"
        }
    }

    func scan(items: [Int]) -> Int {
        var total = 0x10 + 0b1010 + 0o17
        let ratio = 1.5e2
        _ = ratio
        outer: for item in items where item > 0 {
            if item == 42 {
                break outer
            }
            total += item
        }
        #if DEBUG
        let flag: Bool? = true
        if let active = flag, active != false {
            return total
        }
        #else
        return total
        #endif
        return total
    }
}
