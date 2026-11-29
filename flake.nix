{
  description = "yokoso: a desktop shell for Wayland";

  inputs.nixpkgs.url = "github:NixOS/nixpkgs/nixos-unstable";

  outputs =
    { self, nixpkgs }:
    let
      forAllSystems =
        f:
        nixpkgs.lib.genAttrs [
          "x86_64-linux"
          "aarch64-linux"
        ] (system: f nixpkgs.legacyPackages.${system});
    in
    {
      packages = forAllSystems (pkgs: {
        default = pkgs.callPackage ./nix/package.nix { };
      });

      homeManagerModules.default = import ./nix/hm-module.nix self;
      nixosModules.default = import ./nix/nixos-module.nix self;

      # The modules evaluated with what they are given, and what they write
      # read by yokoso itself.
      checks = forAllSystems (pkgs: {
        hm-module = pkgs.callPackage ./nix/hm-check.nix {
          module = self.homeManagerModules.default;
          yokoso = self.packages.${pkgs.stdenv.hostPlatform.system}.default;
        };
        nixos-module = pkgs.callPackage ./nix/nixos-check.nix {
          module = self.nixosModules.default;
          yokoso = self.packages.${pkgs.stdenv.hostPlatform.system}.default;
        };
      });

      devShells = forAllSystems (pkgs: {
        default = pkgs.mkShell {
          packages = with pkgs; [
            cargo
            rustc
            clippy
            rustfmt
            rust-analyzer
            pkg-config
            # The stand: a headless sway with niri in it, and pictures of it.
            sway
            niri
            grim
            imagemagick
            jq
            wlrctl
            wtype
            wl-clipboard
            dbus
          ];
          buildInputs = with pkgs; [
            wayland
            libxkbcommon
            # The lock screen asks PAM.
            linux-pam
          ];
          # EGL and GLES are opened at run time, through libglvnd.
          LD_LIBRARY_PATH = pkgs.lib.makeLibraryPath (
            with pkgs;
            [
              libglvnd
              wayland
              libxkbcommon
              fontconfig
            ]
          );
        };
      });
    };
}
