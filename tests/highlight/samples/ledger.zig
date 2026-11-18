//! A small ledger of transfers between accounts, to show Zig's syntax.
const std = @import("std");
const assert = std.debug.assert;

/// Why a transfer was refused.
pub const TransferError = error{ Overdraft, UnknownAccount, Closed };

pub const Flags = packed struct(u8) {
    linked: bool = false,
    pending: bool = false,
    padding: u6 = 0,
};

const Kind = enum(u2) { debit, credit, both };

const Entry = union(enum) {
    open: u64,
    transfer: struct { from: u32, to: u32, amount: u64 },
    close,
};

pub fn LedgerType(comptime capacity: usize) type {
    return struct {
        const Ledger = @This();

        balances: [capacity]i64 = @splat(0),
        count: usize = 0,
        log: ?*std.ArrayList(Entry) = null,

        pub fn open(ledger: *Ledger, initial: u64) !u32 {
            if (ledger.count == capacity) return error.Closed;
            defer ledger.count += 1;
            ledger.balances[ledger.count] = @intCast(initial);
            return @intCast(ledger.count);
        }

        /// Moves `amount`, or fails without changing anything.
        pub fn transfer(
            ledger: *Ledger,
            from: u32,
            to: u32,
            amount: u64,
        ) TransferError!void {
            assert(from != to);
            if (from >= ledger.count or to >= ledger.count) {
                return error.UnknownAccount;
            }
            const delta: i64 = @intCast(amount);
            if (ledger.balances[from] < delta) return error.Overdraft;
            ledger.balances[from] -= delta;
            ledger.balances[to] += delta;
        }

        fn total(ledger: *const Ledger) i64 {
            var sum: i64 = 0;
            for (ledger.balances[0..ledger.count], 0..) |balance, index| {
                _ = index;
                sum +%= balance;
            }
            return sum;
        }
    };
}

fn describe(kind: Kind, flags: Flags) []const u8 {
    return switch (kind) {
        .debit => if (flags.pending) "pending debit" else "debit",
        .credit => "credit",
        .both => blk: {
            const text = "both\t\"sides\"";
            break :blk text;
        },
    };
}

fn checksum(bytes: []const u8) u32 {
    var hash: u32 = 0x811c_9dc5;
    var index: usize = 0;
    outer: while (index < bytes.len) : (index += 1) {
        if (bytes[index] == '\n') continue :outer;
        hash = (hash ^ bytes[index]) *% 16_777_619;
    }
    return hash;
}

const usage =
    \\usage: ledger [--verbose] <file>
    \\  prints each account's balance // not a comment
;

test "transfers keep the total" {
    var ledger: LedgerType(4) = .{};
    const a = try ledger.open(100);
    const b = try ledger.open(0);
    try ledger.transfer(a, b, 60);
    ledger.transfer(a, b, 60) catch |err| switch (err) {
        error.Overdraft => {},
        else => unreachable,
    };
    try std.testing.expectEqual(@as(i64, 100), ledger.total());
    try std.testing.expect(checksum(usage) != 0 and 1.5e3 > 0.25);
    const entry: Entry = .{ .transfer = .{ .from = a, .to = b, .amount = 60 } };
    const maybe: ?Kind = if (entry == .close) null else .both;
    _ = describe(maybe orelse .debit, .{ .linked = true });
    _ = undefined;
}
