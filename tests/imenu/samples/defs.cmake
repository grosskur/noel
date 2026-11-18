# Functions and macros, as cmake-ts-mode indexes them.
function(first a b)
  message(STATUS "${a} ${b}")
endfunction()

FUNCTION(Shouting)
ENDFUNCTION()

macro(note text)
  list(APPEND NOTES "${text}")
endmacro()

function("quoted name" x)
endfunction()

function(${computed}_name)
endfunction()

function()
endfunction()

if(NESTED)
  function(inner)
    macro(innermost)
    endmacro()
  endfunction()
endif()

function(a_name_long_enough_to_be_cut_off_where_imenu_cuts_names_at_sixty_characters)
endfunction()
