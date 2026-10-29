"""A sample for Starlark indentation cycling, in buildifier's style."""

load("@rules_cc//cc:defs.bzl", "cc_library")

_COPTS = [
    "-Wall",
    "-Werror",
]

def sample_library(name, srcs = [], deps = [], **kwargs):
    """Declares a library with the default options.

    Args:
        name: the target's name.
    """
    if not srcs:
        fail("sample_library needs sources")
    for src in srcs:
        if src.endswith(".h"):
            continue
    cc_library(
        name = name,
        srcs = srcs,
        copts = _COPTS + select({
            "//conditions:default": [],
            ":opt": ["-O2"],
        }),
        deps = deps,
        **kwargs
    )

def _impl(ctx):
    out = ctx.actions.declare_file(ctx.label.name + ".txt")
    ctx.actions.write(
        output = out,
        content = "\n".join([f.path for f in ctx.files.srcs]),
    )
    return [DefaultInfo(files = depset([out]))]

sample_rule = rule(
    implementation = _impl,
    attrs = {
        "srcs": attr.label_list(allow_files = True),
    },
)
