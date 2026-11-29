#!/bin/bash
# shell comment.  Two.
x=1
foo() {
  if [ -n "$1" ]; then
    echo "$1" | grep a
  fi
  local y=2
}
for f in a b; do
  echo $f > out.txt
done
unset x
cat <<END
here doc.  text
END
foo bar
