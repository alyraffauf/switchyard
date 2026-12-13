{
  apple-sdk_26,
  lib,
  rustPlatform,
  stdenv,
}:
rustPlatform.buildRustPackage {
  pname = "switchyard-sw";
  version = (lib.importTOML ../Cargo.toml).workspace.package.version;
  src = ../.;
  cargoLock.lockFile = ../Cargo.lock;
  cargoBuildFlags = ["-p" "sw"];
  cargoTestFlags = ["-p" "sw"];
  buildInputs = lib.optionals stdenv.hostPlatform.isDarwin [apple-sdk_26];

  meta = with lib; {
    description = "Switchyard's terminal browser picker";
    homepage = "https://github.com/alyraffauf/switchyard";
    license = licenses.gpl3Plus;
    platforms = platforms.linux ++ platforms.darwin;
    mainProgram = "sw";
  };
}
