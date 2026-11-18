# Tools (and tests).
cmake_minimum_required(VERSION 3.20)
project(demo LANGUAGES C)

set(SOURCES main.c "a (b.c" [[c d]])
set(PREFIX "$ENV{HOME}/${NAME}" CACHE PATH "it's here")

if(NOT (A AND B) OR C)  # ]
  message(STATUS "in {braces} ${X}")
else()
  add_library(x ${SOURCES})
endif()

function(add_tool name)
  foreach(arg IN LISTS ARGN)
    add_executable(${name}-${arg} tools/${arg}.c)
  endforeach()
endfunction()

macro(note text)
  list(APPEND NOTES "${text}")
endmacro()

add_tool(report a b)
