{ pkgs, controller, port, panelPatch, painter }:
let
  inherit (pkgs) lib;
  runtime = with pkgs; [ wayland libxkbcommon libGL vulkan-loader libx11 libxcursor libxi libxrandr ];
in pkgs.rustPlatform.buildRustPackage {
  pname = "starflux-native";
  version = (builtins.fromTOML (builtins.readFile ../Cargo.toml)).package.version;
  src = lib.fileset.toSource {
    root = ../.;
    fileset = lib.fileset.unions [
      ../examples/native-projects/src ../examples/native-projects/build.rs
      ../examples/native-projects/Cargo.toml ../examples/native-projects/Cargo.lock
      ../vendor ../packaging/starflux.svg ../src/native_protocol.rs
    ];
  };
  GHOSTTY_VT_LIB_DIR = port.shell.GHOSTTY_VT_LIB_DIR;
  postPatch = ''
    cp ${painter} examples/native-projects/src/production_paint/starport.rs
  '';
  patches = [ panelPatch ];
  cargoRoot = "examples/native-projects";
  buildAndTestSubdir = "examples/native-projects";
  cargoLock = {
    lockFile = ../examples/native-projects/Cargo.lock;
    allowBuiltinFetchGit = true;
  };
  nativeBuildInputs = with pkgs; [ pkg-config makeWrapper librsvg rustPlatform.bindgenHook ];
  buildInputs = runtime ++ [ pkgs.aws-lc ];
  # These integration fixtures require a separate, unshipped controller example.
  checkFlags = map (name: "--skip=tests::${name}") [
    "broker_fixture" "menu_uses_complete_indices_and_current_portfolio_order"
    "quiet_input_under_stream_and_history_search" "render_both_widths_and_overlays"
    "switch_preserves_pty_draft_split_scroll_selection_and_routing"
  ];
  postInstall = ''
    makeWrapper "$out/bin/flux-native-preview" "$out/bin/starflux-native" \
      --prefix PATH : ${controller}/bin \
      --set STARFLUX_NATIVE_CONTROLLER ${controller}/bin/starflux \
      --prefix LD_LIBRARY_PATH : ${lib.makeLibraryPath runtime}
  '';
}
