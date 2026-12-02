# Home Manager: yokoso installed, its config written from `settings`. What
# the settings window changes stays in overrides.toml beside it, apart; its
# "Copy as Nix" gives what to take into `settings`.
self:
{
  config,
  lib,
  pkgs,
  ...
}:

let
  cfg = config.programs.yokoso;
  toml = pkgs.formats.toml { };
in
{
  options.programs.yokoso = {
    enable = lib.mkEnableOption "yokoso, a desktop shell for Wayland";

    package = lib.mkOption {
      type = lib.types.package;
      default = self.packages.${pkgs.stdenv.hostPlatform.system}.default;
      defaultText = lib.literalExpression "yokoso.packages.\${system}.default";
      description = "The yokoso package.";
    };

    settings = lib.mkOption {
      type = toml.type;
      default = { };
      example = lib.literalExpression ''
        {
          bar.position = "bottom";
          look.theme = "light";
          notifications.rules = [
            { app = "Chat"; action = "quiet"; }
          ];
        }
      '';
      description = ''
        What goes into `$XDG_CONFIG_HOME/yokoso/config.toml`. Its keys are in
        `docs/config.md`; `yokoso validate` checks a file.
      '';
    };
  };

  config = lib.mkIf cfg.enable {
    home.packages = [ cfg.package ];
    xdg.configFile."yokoso/config.toml" = lib.mkIf (cfg.settings != { }) {
      source = toml.generate "yokoso-config.toml" cfg.settings;
    };
  };
}
