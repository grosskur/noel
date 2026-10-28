#!/bin/bash
function a { :; }
function b() { :; }
function  c  ()
{
  :
}
d() { :; }
e ()
{
  :
}
  f() { :; }
function g-h { :; }
i-j() { :; }
k.l() { :; }
cat <<EOT
heredoc_fn() { :; }
function in_heredoc { :; }
EOT
cat <<'EOT'
quoted_heredoc() { :; }
EOT
cat <<-EOT
	dash_heredoc() { :; }
	EOT
echo "
string_fn() { :; }
"
# comment_fn() { :; }
x=1; y() { :; }
function 1bad { :; }
ünï() { :; }
function () { :; }
m(){ :; }
n ( ) { :; }
function o
{
  :
}
last() { :; }
