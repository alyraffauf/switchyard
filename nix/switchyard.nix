{
  glib,
  gtk4,
  lib,
  libadwaita,
  pkg-config,
  rustPlatform,
  wrapGAppsHook4,
}:
rustPlatform.buildRustPackage {
  pname = "switchyard";
  version = (lib.importTOML ../Cargo.toml).workspace.package.version;
  src = ../.;
  cargoLock.lockFile = ../Cargo.lock;

  nativeBuildInputs = [
    glib
    pkg-config
    wrapGAppsHook4
  ];

  buildInputs = [
    glib
    gtk4
    libadwaita
  ];

  postInstall = ''
    install -Dm644 data/io.github.alyraffauf.Switchyard.desktop \
      $out/share/applications/io.github.alyraffauf.Switchyard.desktop
    install -Dm644 data/io.github.alyraffauf.Switchyard.metainfo.xml \
      $out/share/metainfo/io.github.alyraffauf.Switchyard.metainfo.xml
    install -Dm644 data/icons/hicolor/scalable/apps/io.github.alyraffauf.Switchyard.svg \
      $out/share/icons/hicolor/scalable/apps/io.github.alyraffauf.Switchyard.svg
  '';

  meta = with lib; {
    description = "A configurable default browser for Linux";
    homepage = "https://github.com/alyraffauf/switchyard";
    license = licenses.gpl3Plus;
    platforms = platforms.linux;
    mainProgram = "switchyard";
  };
}
