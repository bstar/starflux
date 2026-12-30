# Optional browser QA against this checkout's existing lock. Keep these
# packages out of the desktop and the reviewed remote preview environment.
let
  flux = builtins.getFlake ("git+file://" + toString ../.);
  system = builtins.currentSystem;
  pkgs = flux.inputs.nixpkgs.legacyPackages.${system};
in pkgs.mkShell {
  inputsFrom = [ flux.devShells.${system}.default ];
  packages = [ pkgs.chromium pkgs.prettier pkgs.ruff pkgs.bashInteractive ];
}
