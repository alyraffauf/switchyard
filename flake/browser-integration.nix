# Home Manager owns the links and retires them with the generation.
{
  pkgs,
  package,
  configHome,
}: let
  inherit (pkgs) lib;
  darwin = pkgs.stdenv.hostPlatform.isDarwin;
  name = "io.github.alyraffauf.switchyard";
  support = "Library/Application Support";
  host =
    if darwin
    then "${package}/Applications/Switchyard.app/Contents/MacOS/switchyard-native-host"
    else
      pkgs.writeShellScript "switchyard-native-host" ''
        # Browsers can export library paths from a different nixpkgs revision.
        unset LD_LIBRARY_PATH
        exec ${lib.getExe package} --native-host "$@"
      '';
  manifest = permissions: {
    text = builtins.toJSON ({
        inherit name;
        description = "Switchyard browser selector";
        type = "stdio";
        path = toString host;
      }
      // permissions);
  };
  chromium = manifest {
    allowed_origins = [
      "chrome-extension://ncehhpikkabfdcceimdhjjjodogflokc/"
      "chrome-extension://gmdmmjfmpfbmddgphjbkbbmdolkifloi/"
    ];
  };
  firefox = manifest {
    allowed_extensions = ["switchyard@alyraffauf.github.io"];
  };
  base =
    if darwin
    then support
    else configHome;
  chromeDirs =
    ["net.imput.helium" "BraveSoftware/Brave-Browser"]
    ++ (
      if darwin
      then ["Google/Chrome" "Chromium" "Microsoft Edge" "Vivaldi"]
      else ["google-chrome" "chromium" "microsoft-edge" "vivaldi"]
    );
in
  lib.genAttrs (map (dir: "${base}/${dir}/NativeMessagingHosts/${name}.json") chromeDirs) (_: chromium)
  // (
    if darwin
    then {"${support}/Mozilla/NativeMessagingHosts/${name}.json" = firefox;}
    else lib.genAttrs (map (dir: "${dir}/native-messaging-hosts/${name}.json") [".mozilla" ".librewolf"]) (_: firefox)
  )
