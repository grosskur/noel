// A sample for Kotlin's indentation, following the official Kotlin
// coding conventions (4 spaces, matching ktlint and ktfmt --kotlinlang-style).
@file:JvmName("Sample")

package example.sample

import kotlin.math.max

/**
 * Configuration for a run.
 *
 * @property count how many iterations to run.
 */
@Suppress("unused")
data class Options(
    val count: Int = 1,
    val name: String = "sample",
    val mode: Mode = Mode.QUIET,
) : Comparable<Options>,
    AutoCloseable {
    var active: Boolean = true
        get() = field && count > 0
        set(value) {
            field = value
        }

    val summary: String by lazy {
        "$name($count)"
    }

    constructor(name: String) :
        this(count = 1, name = name) {
        active = name.isNotEmpty()
    }

    override fun compareTo(other: Options): Int =
        compareValuesBy(
            this,
            other,
            Options::name,
            Options::count,
        )

    override fun close() {
        active = false
    }

    companion object {
        fun parse(args: List<String>): Options {
            var count = 1
            var name = "sample"
            var mode = Mode.QUIET
            for (arg in args) {
                if (arg.startsWith("--count=")) {
                    count = arg.removePrefix("--count=").toInt()
                } else if (
                    arg == "--loud" ||
                    arg == "-l"
                ) {
                    mode = Mode.LOUD
                } else {
                    name = arg
                }
            }
            return Options(count, name, mode)
        }
    }
}

enum class Mode(val level: Int) {
    QUIET(0),
    LOUD(1);

    fun describe(): String =
        when (this) {
            QUIET -> "quiet"
            LOUD -> "loud"
        }
}

fun <T> clampAll(
    values: List<T>,
    floor: T,
): List<T>
    where T : Comparable<T>,
          T : Number {
    return values
        .filter { value ->
            value >= floor
        }
        .map {
            max(it.toInt(), floor.toInt())
        }
        .map { floor }
}

fun classify(value: Any?): String {
    val label =
        when (val x = value) {
            null -> "missing"
            0,
            1 -> "tiny"
            in 2..10 ->
                "small($x)"
            is String -> {
                val trimmed = x.trim()
                trimmed.ifEmpty { "blank" }
            }
            else -> "other"
        }
    val combined = label +
        "!" +
        (value?.toString()
            ?: "none")
    val ok = combined.isNotEmpty() ||
        label == "tiny" &&
        label.length > 1
    if (!ok)
        return ""
    else
        return try {
            val block = """
                usage: sample [options]
                  --count=<n>
            """.trimIndent()
            if (block.isNotEmpty()) {
                combined
            } else {
                ""
            }
        } catch (e: IllegalStateException) {
            e.message ?: "error"
        } finally {
            check(combined.isNotEmpty())
        }
}

fun loopExample(limit: Int): Int {
    var total = 0
    var i = 0
    do {
        total += i
        i++
    } while (i < limit)
    return total
}
