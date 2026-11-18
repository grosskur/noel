//! A sample for Zig's indentation. It is `zig fmt`-clean.
const std = @import("std");
const assert = std.debug.assert;

const usage =
    \\usage: sample [options]
    \\
    \\  --count=<n>  how many
;

pub const Options = struct {
    count: u32 = 1,
    name: []const u8 =
        "sample",
    mode: enum { quiet, loud } = .quiet,

    /// Reads the options from `args`.
    pub fn parse(
        gpa: std.mem.Allocator,
        args: []const []const u8,
    ) !Options {
        var options: Options = .{};
        for (args) |arg| {
            if (std.mem.startsWith(u8, arg, "--count=")) {
                options.count = try std.fmt.parseInt(u32, arg["--count=".len..], 10);
            } else if (std.mem.eql(u8, arg, "--loud") or
                std.mem.eql(u8, arg, "-l"))
            {
                options.mode = .loud;
            } else {
                options.name = try gpa.dupe(u8, arg);
            }
        }
        return options;
    }
};

fn report(options: Options, out: anytype) !void {
    // An operator's lines are a level in, and the list after them isn't.
    try out.print("{s}: " ++
        "{d} of {d}\n", .{
        options.name,
        options.count,
        limit(options),
    });
    const total =
        options.count +
        limit(options);
    const scaled = options.count *
        2 + total;
    const label = if (options.mode == .loud)
        "LOUD"
    else if (scaled > 10)
        "big"
    else
        "small";
    const text = std.mem.trim(u8, label, " ")
        .ptr[0..label.len]
        .len;
    try out.print(
        \\{s}
        \\{d}
    , .{ label, text });
    out.flush() catch |err| switch (err) {
        error.WriteFailed,
        error.Closed,
        => return,
        else => |e| return e,
    };
    const fallback = out.take() catch
        return error.Empty;
    _ = fallback;
}

fn limit(options: Options) u32 {
    return switch (options.mode) {
        .quiet => 1,
        .loud => blk: {
            var n: u32 = 0;
            while (n < options.count) : (n += 1) {
                if (n > 100)
                    break;
            }
            break :blk n;
        },
    };
}

test "limits" {
    const cases = [_]struct { Options, u32 }{
        .{ .{}, 1 },
        .{ .{ .count = 3, .mode = .loud }, 3 },
    };
    for (
        cases,
        0..,
    ) |
        case,
        index,
    | {
        _ = index;
        try std.testing.expectEqual(case[1], limit(case[0]));
    }
    try std.testing.expect(usage.len > 0 and
        (cases.len == 2 or
            cases.len == 3));
    assert(cases[
        0
    ][1] == 1);
}
