# The NixOS module, evaluated on its own: validates the generated greeter
# config with `yokoso validate` and checks the cage wrapper script syntax.
{
  lib,
  pkgs,
  runCommand,
  module,
  yokoso,
}:

let
  evaluated = lib.evalModules {
    modules = [
      module
      {
        options.security.pam.services = lib.mkOption { type = lib.types.attrsOf lib.types.anything; };
        options.services.greetd = {
          enable = lib.mkOption { type = lib.types.bool; };
          vt = lib.mkOption { type = lib.types.ints.positive; };
          settings = lib.mkOption { type = lib.types.attrsOf lib.types.anything; };
        };
        options.systemd.services = lib.mkOption { type = lib.types.attrsOf lib.types.anything; };
        options.systemd.tmpfiles.rules = lib.mkOption { type = lib.types.listOf lib.types.str; };
        options.environment.systemPackages = lib.mkOption { type = lib.types.listOf lib.types.package; };
        config._module.args.pkgs = pkgs;
        config.services.yokoso = {
          enable = true;
          package = yokoso;
          greeter = {
            enable = true;
            settings = {
              greeter = {
                session = "niri";
                show_users = true;
              };
              look.theme = "dark";
            };
            extraEnvironment = {
              XCURSOR_SIZE = "24";
            };
          };
        };
      }
    ];
  };
  wrapper = evaluated.config.services.greetd.settings.default_session.command;
in
runCommand "yokoso-nixos-module-check" { } ''
  ${pkgs.bash}/bin/bash -n ${wrapper}
  cfgdir=$(sed -n 's/^export XDG_CONFIG_HOME=//p' ${wrapper} | tr -d "'")
  test -n "$cfgdir"
  ${lib.getExe' yokoso "yokoso"} validate "$cfgdir/yokoso/config.toml"
  grep -q 'session = "niri"' "$cfgdir/yokoso/config.toml"
  touch $out
''
