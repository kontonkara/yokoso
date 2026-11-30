# NixOS module: PAM service for `yokoso lock`, and an optional greetd greeter
# running `yokoso greeter` inside cage with an agreety fallback.
self:
{
  config,
  lib,
  pkgs,
  ...
}:

let
  cfg = config.services.yokoso;
  toml = pkgs.formats.toml { };
  configFile = toml.generate "yokoso-greeter.toml" cfg.greeter.settings;

  configEntries = [
    {
      name = "yokoso/config.toml";
      path = configFile;
    }
  ]
  ++ lib.optional (cfg.greeter.paletteFile != null) {
    name = "stylix/palette.json";
    path = cfg.greeter.paletteFile;
  };
  configDir = pkgs.linkFarm "yokoso-greeter-config" configEntries;

  sessionShare =
    if config.services ? displayManager && config.services.displayManager ? sessionData then
      "${config.services.displayManager.sessionData.desktops}/share"
    else
      "/run/current-system/sw/share";

  xkb = (config.services.xserver or { }).xkb or { };
  xkbEnv = lib.filterAttrs (_: v: v != "") {
    XKB_DEFAULT_LAYOUT = xkb.layout or "";
    XKB_DEFAULT_VARIANT = xkb.variant or "";
    XKB_DEFAULT_OPTIONS = xkb.options or "";
  };
  envExports = lib.concatStringsSep "\n" (
    lib.mapAttrsToList (name: value: "export ${name}=${lib.escapeShellArg value}") (
      xkbEnv // cfg.greeter.extraEnvironment
    )
  );

  greeterWrapper = pkgs.writeShellScript "yokoso-greeter-session" ''
    set -u
    export XDG_CONFIG_HOME=${lib.escapeShellArg configDir}
    export XDG_STATE_HOME=/var/lib/yokoso
    export XDG_DATA_DIRS="${sessionShare}:/run/current-system/sw/share:''${XDG_DATA_DIRS:-/usr/local/share:/usr/share}"
    ${envExports}

    # On hybrid laptops, prefer an integrated GPU so cage never wakes a
    # suspended discrete NVIDIA GPU.
    if [ -z "''${WLR_RENDER_DRM_DEVICE:-}" ]; then
      for node in /dev/dri/renderD*; do
        [ -e "$node" ] || continue
        driver=$(basename "$(readlink -f "/sys/class/drm/$(basename "$node")/device/driver" 2>/dev/null || true)")
        case "$driver" in
          amdgpu|i915|xe|nouveau|vc4|v3d|panfrost|etnaviv|msm|virtio-pci)
            export WLR_RENDER_DRM_DEVICE="$node"
            if [ -z "''${__EGL_VENDOR_LIBRARY_FILENAMES:-}" ] && [ -r /run/opengl-driver/share/glvnd/egl_vendor.d/50_mesa.json ]; then
              export __EGL_VENDOR_LIBRARY_FILENAMES=/run/opengl-driver/share/glvnd/egl_vendor.d/50_mesa.json
            fi
            break
            ;;
        esac
      done
    fi

    ${lib.getExe pkgs.cage} -s -d -- ${lib.getExe cfg.package} greeter
    status=$?
    if [ "$status" -ne 0 ]; then
      exec ${pkgs.greetd}/bin/agreety --cmd "${pkgs.shadow}/bin/login"
    fi
  '';
in
{
  options.services.yokoso = {
    enable = lib.mkEnableOption "yokoso system integration (PAM service for lock screen and optional greeter)";

    package = lib.mkOption {
      type = lib.types.package;
      default = self.packages.${pkgs.stdenv.hostPlatform.system}.default;
      defaultText = lib.literalExpression "yokoso.packages.\${system}.default";
      description = "The yokoso package.";
    };

    greeter = {
      enable = lib.mkEnableOption "the yokoso login screen under greetd";

      settings = lib.mkOption {
        inherit (toml) type;
        default = { };
        example = lib.literalExpression ''
          {
            greeter = {
              session = "niri";
              show_users = true;
            };
            look.theme = "dark";
          }
        '';
        description = "TOML configuration passed to `yokoso greeter` via `$XDG_CONFIG_HOME/yokoso/config.toml`.";
      };

      paletteFile = lib.mkOption {
        type = lib.types.nullOr lib.types.path;
        default = null;
        description = "Optional base16 `palette.json` linked at `$XDG_CONFIG_HOME/stylix/palette.json` for `look.palette = \"stylix\"`.";
      };

      extraEnvironment = lib.mkOption {
        type = lib.types.attrsOf lib.types.str;
        default = { };
        example = {
          XCURSOR_THEME = "Bibata-Modern-Ice";
          XCURSOR_SIZE = "24";
        };
        description = "Extra environment variables exported before starting cage and `yokoso greeter`.";
      };

      avatars = lib.mkOption {
        type = lib.types.attrsOf lib.types.path;
        default = { };
        example = lib.literalExpression "{ alice = ./alice.png; }";
        description = "Per-user avatar pictures linked at `/etc/yokoso/avatars/<user>` so the greeter can read them without home directory access.";
      };

      backgrounds = lib.mkOption {
        type = lib.types.attrsOf lib.types.path;
        default = { };
        example = lib.literalExpression "{ alice = ./wallpaper.jpg; }";
        description = "Per-user wallpaper pictures linked at `/etc/yokoso/backgrounds/<user>` so the greeter can display blurred backdrops without home directory access.";
      };
    };
  };

  config = lib.mkIf cfg.enable (
    lib.mkMerge [
      {
        # `yokoso lock` checks the password against this PAM service by default.
        security.pam.services.yokoso = { };
      }
      (lib.mkIf cfg.greeter.enable {
        services.greetd = {
          enable = true;
          settings.default_session = {
            command = "${greeterWrapper}";
            user = "greeter";
          };
        };
        # greetd's default idle type leaves console text on screen.
        systemd.services.greetd.serviceConfig.Type = lib.mkForce "simple";
        systemd.tmpfiles.rules = [ "d /var/lib/yokoso 0700 greeter greeter -" ];
        environment.systemPackages = [ cfg.package ];
        environment.etc =
          lib.mapAttrs' (
            name: picture: lib.nameValuePair "yokoso/avatars/${name}" { source = picture; }
          ) cfg.greeter.avatars
          // lib.mapAttrs' (
            name: picture: lib.nameValuePair "yokoso/backgrounds/${name}" { source = picture; }
          ) cfg.greeter.backgrounds;
      })
    ]
  );
}
