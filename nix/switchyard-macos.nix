{
  apple-sdk_26,
  icnsify,
  lib,
  librsvg,
  rcodesign,
  rustPlatform,
}:
rustPlatform.buildRustPackage {
  pname = "switchyard";
  version = (lib.importTOML ../Cargo.toml).workspace.package.version;
  src = ../.;
  cargoLock.lockFile = ../Cargo.lock;

  # Linking against an older SDK opts AppKit out of Liquid Glass.
  buildInputs = [apple-sdk_26];

  nativeBuildInputs = [
    icnsify
    librsvg
    rcodesign
  ];

  postInstall = ''
    bundle="$out/Applications/Switchyard.app/Contents"
    mkdir -p "$bundle/MacOS" "$bundle/Resources"
    mv "$out/bin/switchyard" "$bundle/MacOS/"
    ln -s switchyard "$bundle/MacOS/switchyard-native-host"
    ln -s "$bundle/MacOS/switchyard" "$out/bin/switchyard"
    substitute macos/Info.plist "$bundle/Info.plist" --replace-fail @VERSION@ "$version"
    rsvg-convert -w 1024 -h 1024 data/icons/hicolor/scalable/apps/io.github.alyraffauf.Switchyard.svg -o icon.png
    icnsify icon.png -o "$bundle/Resources/Switchyard.icns"
  '';

  postFixup = ''
    rcodesign sign "$out/Applications/Switchyard.app"
  '';

  meta = {
    description = "A rules-based browser launcher for macOS";
    homepage = "https://github.com/alyraffauf/switchyard";
    license = lib.licenses.gpl3Plus;
    platforms = lib.platforms.darwin;
    mainProgram = "switchyard";
  };
}
