// Indented in 4-space Swift style (Xcode / Swift.org, unindented #if body,
// switch-aligned case/default labels).
import Foundation

#if canImport(OSLog)
import OSLog
#endif

/**
 * Multi-line doc comment.
 * Second line aligned on star.
 */
@MainActor
@available(macOS 14, *)
public final class Pipeline<
    Input: Sendable,
    Output: Sendable
>: CustomStringConvertible
    where Input: Hashable,
          Output: Equatable
{
    public var description: String {
        "Pipeline"
    }

    public var count: Int = 0 {
        willSet {
            print(newValue)
        }
        didSet {
            if count < 0 {
                count = 0
            }
        }
    }

    public var label: String {
        get {
            description
        }
        set(newLabel) {
            _ = newLabel
        }
    }

    public init(
        seed: Int,
        scale: Int = 1
    ) {
        self.count = seed * scale
    }

    public func transform(
        items: [Input],
        using mapper: @escaping (Input) throws -> Output
    ) throws -> [Output] {
        guard
            !items.isEmpty,
            let first = items.first
        else {
            return []
        }

        var result: [Output] = []
        let lookup: [String: Int] = [
            "one": 1,
            "two": 2,
        ]
        _ = (first, lookup)

        for item in items {
            do {
                let value = try mapper(item)
                result.append(value)
            } catch let error as NSError where error.code == 1 {
                continue
            } catch {
                throw error
            }
        }

        if result.isEmpty {
            return []
        } else if result.count == 1 {
            return result
        } else {
            return result
        }
    }

    public func classify(_ value: Int) -> String {
        switch value {
        case 0:
            return "zero"
        case 1,
            2,
            3:
            return "small"
        case let n where n > 10:
            let doubled =
                n * 2
                + 1
            return "\(doubled)"
        default:
            return "other"
        }
    }

    public func chain(_ values: [Int]) -> [String] {
        let filtered = values
            .filter { item in
                item > 0
            }
            .map { [weak self] item -> String in
                guard self != nil else { return "" }
                return "\(item)"
            }

        let summary = filtered.isEmpty
            ? "none"
            : filtered.joined(separator: ", ")

        let banner = """
            Line one
              Indented line two
            """

        var step = 0
        repeat {
            step += 1
        } while step < 3

        #if DEBUG
        print(summary, banner, step)
        #elseif RELEASE
        _ = summary
        #else
        _ = banner
        #endif

        return filtered
    }
}

public enum State {
    case idle
    case running(
        progress: Double,
        label: String
    )
    case failed(Error)
}

public protocol Processor {
    associatedtype Item
    func process(
        _ item: Item
    ) async throws -> Bool
}

extension Pipeline {
    func helper() {
        let pairs = [
            (1, "a"),
            (2, "b"),
        ]
        _ = pairs
    }
}
