# Two spaces, as in nixfmt.
{ lib, pkgs }:
let
  name = "world";
  greet = who: "Hello, ${who}!";
in
{
  message = greet name;
  tools = [
    pkgs.git
    pkgs.ripgrep
  ];
  settings = {
    enable = true;
    paths.home = ./home;
  };
  example =
    if name == "" then
      null
    else
      name;
}
