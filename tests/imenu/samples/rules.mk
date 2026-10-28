CC := gcc
CFLAGS ?= -O2
LDFLAGS += -lm
SHELL_OUT != date
export EXP = 1
override OVR = 2
export
  INDENTED = 3
	TABBED_VAR = 4
all: prog

prog: main.o util.o
	$(CC) -o $@ $^
	@echo "Linking: $@"
	FOO=bar ./configure --prefix=/usr

%.o: %.c
	$(CC) -c $<

prog: CFLAGS += -g
.PHONY: all clean
clean::
	rm -f *.o

ifeq ($(X),1)
  indented_rule: dep
Y = 1
endif

define MACRO
body: here
endef

# commented: rule
a b c: d
objs = $(SRCS:.c=.o)
vpath %.c src:lib
multi: \
  dep1 \
  dep2
ünï: x
lastvar = 1
