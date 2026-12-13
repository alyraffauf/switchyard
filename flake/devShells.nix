_: {
  perSystem = {
    config,
    lib,
    pkgs,
    ...
  }: {
    devShells.default = pkgs.mkShell {
      packages =
        (with pkgs; [
          cargo
          cargo-llvm-cov
          clippy
          rustc
          rustfmt
          just
        ])
        ++ lib.optionals pkgs.stdenv.hostPlatform.isLinux (with pkgs; [
          glib
          gobject-introspection
          gtk4
          libadwaita
          pkg-config
        ])
        ++ lib.optionals pkgs.stdenv.hostPlatform.isDarwin [pkgs.apple-sdk_26]
        ++ lib.attrValues config.treefmt.build.programs;

      LLVM_COV = "${pkgs.rustc.llvmPackages.llvm}/bin/llvm-cov";
      LLVM_PROFDATA = "${pkgs.rustc.llvmPackages.llvm}/bin/llvm-profdata";

      shellHook = ''
        # Unwrapped cargo builds also need GTK's file chooser settings.
        export XDG_DATA_DIRS="$GSETTINGS_SCHEMAS_PATH:$XDG_DATA_DIRS"
        echo "Installing pre-commit hooks..."
        ${config.pre-commit.installationScript}
        export FLAKE="." NH_FLAKE="."
        echo "👋 Welcome to the switchyard devShell!"
      '';
    };
  };
}
