# Build a complete Playtronics candidate from the installed host definition.
# Only STAR/FLUX changes. Use the desktop's own Chromium for its plan view.
{ os, flux, system ? builtins.currentSystem }:
let
  host = os.nixosConfigurations.playtronics;
  base = os.packages.${system};
  installed = host._module.specialArgs.fleet;
  pinned = import (os.outPath + "/flux-folders") {
    inherit flux system;
    inherit (os.inputs) vtPkgs;
  };
  pkgs = flux.inputs.nixpkgs.legacyPackages.${system};
  controller = pinned.starflux.overrideAttrs (_: {
    STARFLUX_PLAN_CHROMIUM = "${host.pkgs.chromium}/bin/chromium";
  });
  # Use the packaged Playtronics viewer sources, including the STAR/PORT
  # painter. Install the image-aware presenter before the host panel patch.
  presenter = builtins.path {
    name = "presenter.rs";
    path = ../examples/native-projects/src/presenter.rs;
  };
  viewer = pkgs.replaceDependency {
    drv = base.starflux-native.overrideAttrs (old: {
      prePatch = (old.prePatch or "") + ''
        cp ${presenter} examples/native-projects/src/presenter.rs
      '';
    });
    oldDependency = base.starflux;
    newDependency = controller;
  };
  candidate = host.extendModules {
    specialArgs.fleet = installed // { starflux = controller; starflux-native = viewer; };
  };
in
assert installed.starflux.outPath == base.starflux.outPath;
assert installed.starflux-native.outPath == base.starflux-native.outPath;
{
  inherit controller viewer;
  toplevel = candidate.config.system.build.toplevel;
}
