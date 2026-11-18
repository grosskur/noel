# A sample for CMake's indentation: cmake-ts-mode's `indent-region'
# leaves every line of it where it is.
cmake_minimum_required(VERSION 3.20)
project(sample LANGUAGES C)

set(SOURCES
  main.c
  util.c
)
set(NOTE "a quoted argument
   keeps its lines
")
set(RAW [[
    and so does a bracket one
]])

#[[ A bracket comment
      does too. ]]
if(WIN32 AND
  NOT MSVC)
  # A comment that starts a block is a level in.
  add_compile_options(-Wall
    -Wextra
    # A comment among arguments.
    -Wpedantic)
elseif(APPLE)

  # After a blank line too.
  set(MACOS ON)
else()
  foreach(flag IN ITEMS
    -O2
    -g
  )
    # One more level.
    add_compile_options(${flag})
  endforeach()
endif()

function(add_tool name)
  # In a function as well.
  add_executable(${name}
    tools/${name}.c
    "${CMAKE_CURRENT_BINARY_DIR}/gen.c"
    [[literal.c]]
  )
  if(ARGN)
    target_link_libraries(${name} PRIVATE
      ${ARGN}
    )
  endif()
endfunction()

while(count LESS 3)
# cmake-ts-mode's rules don't reach a comment that starts a while,
  math(EXPR count "${count} + 1")
endwhile()

macro(note text)
    # nor one that starts a macro,
  list(APPEND NOTES "${text}")
endmacro()

block()
      # nor one that starts a block: each stays where it is.
  set(scratch 1)
endblock()

# Nor an argument with text before a variable or an escape,
add_tool(report
       -DPREFIX=${CMAKE_INSTALL_PREFIX}
  plain
          a\;b
)
  # nor a command or a comment outside any block.
  add_tool(audit)
