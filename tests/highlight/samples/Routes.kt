// Kotlin syntax that only the vendored grammar parses.

@Routes
context(app: App, _: Log)
fun install(dynamic: Boolean): Int {
    val client = app.client()
    get("/") {
        respond($$"cost $5 $$client $${client.name}\n")
    }
    val block = suspend { client.close() }
    @Suppress("UNUSED")
    for (retry in 1..3)
        client.ping("$retry of $this")
    return when (client) {
        is Http if client.secure -> 1
        else if dynamic -> 2
        else -> -1
    }
}

val handler: context(App) Route.(Int) -> Unit = {}
val schema = $$"""{ "$ref": "$${client}" }"""
val quoted = """"quoted""""
