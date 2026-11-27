# The Home Manager module, evaluated on its own: with Home Manager's two
# options it sets given here, it writes a config yokoso takes.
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
        options.home.packages = lib.mkOption { type = lib.types.listOf lib.types.package; };
        options.xdg.configFile = lib.mkOption {
          type = lib.types.attrsOf (lib.types.submodule { options.source = lib.mkOption { type = lib.types.path; }; });
        };
        config._module.args.pkgs = pkgs;
        config.programs.yokoso = {
          enable = true;
          package = yokoso;
          settings = {
            bar.height = 36;
            bar.right = [ "clock" "battery" ];
            look.theme = "light";
            motion.speed = 1.5;
            notifications.rules = [
              {
                app = "Chat";
                action = "quiet";
              }
            ];
          };
        };
      }
    ];
  };
  written = evaluated.config.xdg.configFile."yokoso/config.toml".source;
in
runCommand "yokoso-hm-module-check" { } ''
  ${lib.getExe' yokoso "yokoso"} validate ${written}
  grep -q 'theme = "light"' ${written}
  touch $out
''
