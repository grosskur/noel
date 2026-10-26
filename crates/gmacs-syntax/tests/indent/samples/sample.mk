# A sample for Makefiles: recipe lines start with a tab.

CC = cc
SRCS = main.c \
	util.c \
	io.c
OBJS = $(SRCS:.c=.o)

.PHONY: all clean

all: prog

prog: $(OBJS)
	$(CC) -o $@ $^
	@echo "built $@"

%.o: %.c
	$(CC) -c -o $@ $< \
	  -Wall

ifeq ($(DEBUG),1)
CFLAGS += -g
else
CFLAGS += -O2
endif

clean:
	rm -f prog $(OBJS)
