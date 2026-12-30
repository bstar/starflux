# Keep the reviewed Preview flake intact. Use the same locked packages as FLUX.
{ flux, system ? builtins.currentSystem }:
let pkgs = flux.inputs.nixpkgs.legacyPackages.${system};
in flux.packages.${system}.starflux.overrideAttrs (_: {
  STARFLUX_PORT_RC = ../src/starport/prompt.bash;
  STARFLUX_PORT_BLE = "${pkgs.blesh}/share/blesh";
  STARFLUX_PORT_FZF = "${pkgs.fzf}";
})
