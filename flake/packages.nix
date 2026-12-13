{inputs, ...}: {
  flake.homeManagerModules.switchyard = import ./hm-module.nix inputs.self;

  perSystem = {
    pkgs,
    self',
    ...
  }: {
    packages =
      {
        sw = pkgs.callPackage ../nix/sw.nix {};
      }
      // pkgs.lib.optionalAttrs pkgs.stdenv.hostPlatform.isLinux {
        default = self'.packages.switchyard;

        # Flatpak/XDG desktop integration installer -- Linux-only concepts.
        browser-setup = pkgs.python3Packages.buildPythonApplication {
          pname = "browser-setup";
          version = "dev";
          src = ../browser-setup;
          pyproject = true;
          build-system = with pkgs.python3.pkgs; [setuptools];
        };

        # GTK GUI, Linux-only.
        switchyard = pkgs.callPackage ../nix/switchyard.nix {};
      }
      // pkgs.lib.optionalAttrs pkgs.stdenv.hostPlatform.isDarwin {
        # Preserve the existing Darwin default for terminal users.
        default = self'.packages.sw;
        switchyard = pkgs.callPackage ../nix/switchyard-macos.nix {};
      };
  };
}
