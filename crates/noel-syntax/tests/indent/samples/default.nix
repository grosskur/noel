# Two spaces, as in nixfmt (RFC 166).
{ lib, pkgs }:
let
  inherit (lib)
    mkIf
    optionalString
    ;
  name = "world";
  greet = who: "Hello, ${who}!";
in
{
  message = greet name;
  tools = [
    pkgs.git
    pkgs.ripgrep
  ]
  ++ [
    pkgs.fd
  ];
  settings = {
    enable = true;
    paths.home = ./home;
  }
  // {
    extra = 1;
  };
  example =
    if name == "" then
      null
    # Fallback branch.
    else if name == "none" then
      "empty"
    else
      name;
}
