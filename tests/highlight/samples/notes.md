# Release notes

The *queue* now retries **failed** jobs, with ~~no~~ a limit, and
`MAX_ATTEMPTS` sets it. See [the design](docs/design.md "Design") or
[the roadmap][roadmap], and <https://example.com/queue>.

## Changes

- Retries back off: 1 s, 2 s, then 4 s.
- A job that fails `MAX_ATTEMPTS` times
  is moved to the *dead* queue.
+ Plus-marked items work too.
* As do starred ones, with **_nested_ emphasis**.

1. Numbered items
2) with parentheses

- [ ] An open task
- [x] A done one

### Configuration

Setext heading
--------------

> Block quotes keep their *emphasis*,
> and `code` too.

```sh Raising the limit
export QUEUE_LIMIT=5   # the default is 3
```

```
plain fenced text
```

    indented code block

| Option | Default |
|--------|---------|
| limit  | 3       |

A line that ends with a backslash\
breaks, and so does one with two spaces  
at its end. Escapes: \*not emphasis\*, &amp; and &#35;.

![a diagram](diagram.png)

<details>
<summary>More</summary>
</details>

---

[roadmap]: docs/roadmap.md "Roadmap"
