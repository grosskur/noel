# Nushell sample.
const DEFAULTS = {
    host: "localhost",
    port: 8080,
}

@example "Greet a user" { greet "Ada" }
export def greet [
    name: string,
    --loud (-l),
]: nothing -> string {
    let msg = $"Hello, ($name)!"
    if $loud {
        $msg | str upcase
    } else {
        $msg
    }
}
