# Build file for a small tool and its library, to show CMake's syntax.
cmake_minimum_required(VERSION 3.20...3.28)
project(ledger VERSION 1.4.2 LANGUAGES C CXX)

#[[ A bracket comment
    over two lines. ]]
set(CMAKE_C_STANDARD 11)
set(LEDGER_SOURCES src/ledger.c src/entry.c "src/with space.c")
set(LEDGER_NOTE [=[kept as written: ${NOT_A_VARIABLE}]=])
option(LEDGER_TESTS "Build the tests" ON)
set(LEDGER_PREFIX "$ENV{HOME}/.local" CACHE PATH "Where to install")

if(NOT CMAKE_BUILD_TYPE AND NOT DEFINED ENV{CI})
  set(CMAKE_BUILD_TYPE Release CACHE STRING "" FORCE)
  message(STATUS "Defaulting to ${CMAKE_BUILD_TYPE}\n\tfor \"${PROJECT_NAME}\"")
elseif(CMAKE_VERSION VERSION_LESS 3.24 OR (WIN32 AND MSVC))
  message(WARNING "old CMake; cache is $CACHE{LEDGER_PREFIX}")
else()
  add_compile_options(-Wall -Wextra $<$<CONFIG:Debug>:-O0>)
endif()

function(ledger_add_test name)
  cmake_parse_arguments(ARG "SLOW" "TIMEOUT" "SOURCES;LIBS" ${ARGN})
  if(NOT ARG_TIMEOUT)
    set(ARG_TIMEOUT 30)
  endif()
  add_executable(${name} ${ARG_SOURCES})
  target_link_libraries(${name} PRIVATE ledger ${ARG_LIBS})
  add_test(NAME ${name} COMMAND ${name})
  set_tests_properties(${name} PROPERTIES TIMEOUT ${ARG_TIMEOUT})
endfunction()

macro(ledger_note text)
  list(APPEND LEDGER_NOTES "${text}")
endmacro()

add_library(ledger STATIC ${LEDGER_SOURCES})
target_include_directories(ledger PUBLIC
  $<BUILD_INTERFACE:${CMAKE_CURRENT_SOURCE_DIR}/include>
  $<INSTALL_INTERFACE:include>
)

foreach(tool IN ITEMS report audit)
  add_executable(ledger-${tool} tools/${tool}.c)
  target_link_libraries(ledger-${tool} PRIVATE ledger)
endforeach()

set(count 0)
while(count LESS 3)
  math(EXPR count "${count} + 1")
  if(count EQUAL 2)
    continue()
  endif()
  ledger_note("pass ${count}")
endwhile()

block(SCOPE_FOR VARIABLES)
  set(scratch TRUE)
  if(scratch STREQUAL "TRUE" AND EXISTS "${CMAKE_SOURCE_DIR}/README.md")
    string(REGEX MATCH "^[0-9]+" major "${PROJECT_VERSION}")
  endif()
endblock()

if(LEDGER_TESTS)
  enable_testing()
  ledger_add_test(test_entry SOURCES tests/entry.c TIMEOUT 5)
  ledger_add_test(test_ledger SLOW
    SOURCES tests/ledger.c tests/util.c
    LIBS m
  )
endif()

install(TARGETS ledger ledger-report ledger-audit
  RUNTIME DESTINATION bin
  ARCHIVE DESTINATION lib)
install(FILES include/ledger.h DESTINATION include)

# What counts as a number, a constant and an escape.
set(LEDGER_ODD -1 .5 1.2.3 ..5 5. 1.2.3.4 0x1F +2 on OFF Y N NO IGNORE X-NOTFOUND)
set(LEDGER_LIST a;b "c;d" a\;b a\ b \${x} ${a${b}} $ENV{a}b @VAR@ ENV{x} "ON" "1")
IF(DEFINED CACHE{LEDGER_ODD} AND NOT 0)
  Message(FATAL_ERROR [[never: ${LEDGER_ODD};\n]])
ENDIF()
