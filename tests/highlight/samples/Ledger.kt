@file:JvmName("Ledger")

package example.ledger

import kotlin.collections.List as Items
import kotlin.math.abs

/**
 * A small ledger of transfers between accounts, showing Kotlin's syntax.
 *
 * /* Nested block comments stay comments. */
 */
const val MAX_ACCOUNTS = 1_024

typealias AccountId = UInt

/**/
enum class Kind(val sign: Int) {
    DEBIT(-1),
    CREDIT(1),
    BOTH(0);

    fun label(): String = name.lowercase()
}

sealed interface Entry {
    data class Open(val account: AccountId, val initial: Long) : Entry
    data class Transfer(val from: AccountId, val to: AccountId, val amount: Long) : Entry
    object Close : Entry
}

interface Auditable {
    fun audit(): Items<Entry>
}

class Ledger(
    private val capacity: Int = MAX_ACCOUNTS,
) : Auditable {
    private val balances = LongArray(capacity)
    private val log = mutableListOf<Entry>()
    var count: Int = 0
        private set

    init {
        require(capacity > 0) { "capacity must be positive: $capacity" }
    }

    constructor() : this(16)

    companion object Factory {
        fun empty(): Ledger = Ledger()
    }

    @Deprecated("Use openAccount instead", level = DeprecationLevel.WARNING)
    fun open(initial: Long): AccountId = openAccount(initial)

    /** Opens a new account with [initial] balance. */
    fun openAccount(initial: Long): AccountId {
        check(count < capacity) { "ledger full (${count}/${capacity})" }
        val id = count.toUInt()
        balances[count++] = initial
        log += Entry.Open(id, initial)
        return id
    }

    override fun audit(): Items<Entry> = log.toList()

    fun summary(): String {
        val data = "accounts"
        val value = count
        return """
            Ledger ($data = $value):
            total = ${balances.take(count).sum()}
        """.trimIndent()
    }

    fun findNonZero(): Int {
        var found = -1
        loop@ for (i in 0 until count) {
            if (balances[i] == 0L) continue
            if (abs(balances[i]) > 0xFF_00L) {
                found = i
                break
            }
        }
        return found
    }

    fun forEachPositive(action: (Long) -> Unit) {
        balances.take(count).forEach { amount ->
            if (amount <= 0L) return@forEach
            action(amount)
        }
    }

    fun `keeps total balance`(): Boolean =
        this@Ledger.count >= 0 && true && !false && null == null
}

fun String.truncate(max: Int): String =
    if (length <= max) this else substring(0, max) + "\u2026\n"

object Checksum {
    fun compute(bytes: ByteArray): UInt {
        var hash = 0x811c_9dc5U
        val mask = 0b1111_1111
        val scale = 1.5e3f
        val sep = '\t'
        for (b in bytes) {
            hash = (hash xor (b.toInt() and mask).toUInt()) * 16_777_619U
        }
        return if (scale > 0.25f && sep != '\n') hash else 0U
    }
}
