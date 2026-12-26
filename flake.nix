{
  description = "STAR/FLUX native terminal and app workspace";
  inputs.nixpkgs.url = "nixpkgs/nixos-unstable";
  inputs.flake-utils.url = "github:numtide/flake-utils";
  outputs = { self, nixpkgs, flake-utils }:
    flake-utils.lib.eachSystem [ "x86_64-linux" "aarch64-linux" ] (system:
      let
        pkgs = nixpkgs.legacyPackages.${system};
        # Keep proprietary tooling opt-in and outside the shipping closure.
        agentPkgs = import nixpkgs {
          inherit system;
          config.allowUnfreePredicate = p:
            builtins.getEnv "STARFLUX_ALLOW_CLAUDE" == "1"
            && pkgs.lib.getName p == "claude-code";
        };
        claude = pkgs.lib.optional (builtins.getEnv "STARFLUX_ALLOW_CLAUDE" == "1") agentPkgs.claude-code;
        # Git flakes omit unindexed pilot helpers. In a trusted checkout
        # import only these regular files, never the whole working directory.
        checkoutFile = folder: name:
          let
            root = builtins.getEnv "PWD";
            dir = root + "/" + folder;
            file = dir + "/" + name;
          in if builtins.pathExists (./. + "/${folder}/${name}") then ./. + "/${folder}/${name}"
             else if root == "" || pkgs.lib.hasPrefix "/nix/store/" root
               || (builtins.readDir root).${folder} or null != "directory"
               || builtins.readFile (root + "/flake.nix") != builtins.readFile ./flake.nix
               || builtins.readFile (root + "/flake.lock") != builtins.readFile ./flake.lock then
               throw "Missing ${folder}/${name}. Run with --impure from the trusted FLUX root."
             else if ((builtins.readDir dir).${name} or null) != "regular" then
               throw "Expected regular ${folder}/${name}"
             else builtins.path { path = file; inherit name; };
        pilotFile = checkoutFile "scripts";
        pilotSource = pkgs.runCommand "starflux-preview-source" {} ''
          mkdir -p $out/scripts $out/docs
          cp ${./flake.nix} $out/flake.nix
          cp ${./flake.lock} $out/flake.lock
          cp ${./docs/agent-skill.md} $out/docs/agent-skill.md
          ${pkgs.lib.concatMapStringsSep "\n" (name: "cp ${pilotFile name} $out/scripts/${name}") [
            "prepare-preview.py" "preview-workspace.py" "validate-host.py" "remote-preflight.py" "preview-source-pins.json"
          ]}
        '';
        androidControl = pkgs.writeShellScriptBin "starflux-android" ''
          export STARFLUX_REMOTE_PATH=${pkgs.lib.makeBinPath [ pkgs.nix pkgs.git pkgs.coreutils pkgs.bashInteractive ]}
          exec ${pkgs.python3}/bin/python3 -IB ${pilotSource}/scripts/remote-preflight.py --android "$@"
        '';
        androidReview = pkgs.writeShellScriptBin "starflux-android-review" ''
          unset EVE_ANDROID_LICENSE_ACCEPTED DISPLAY WAYLAND_SOCKET XAUTHORITY
          export STARFLUX_REMOTE_PATH=${pkgs.lib.makeBinPath [ pkgs.nix pkgs.git pkgs.coreutils pkgs.bashInteractive ]}
          exec ${pkgs.kitty}/bin/kitty --config NONE -o linux_display_server=wayland \
            -o scrollback_lines=100000 --title "Android fixture · license review" \
            ${pkgs.python3}/bin/python3 -IB ${pilotSource}/scripts/remote-preflight.py --android-review "$@"
        '';
        editor = pkgs.writeShellScriptBin "nvim" ''
          exec ${pkgs.neovim-unwrapped}/bin/nvim --clean -i NONE "$@"
        '';
        remotePath = pkgs.lib.makeBinPath (claude ++ [
          androidControl editor package pkgs.codex pkgs.git pkgs.bashInteractive
          pkgs.coreutils pkgs.python3 pkgs.openssh pkgs.tmux pkgs.kitty pkgs.nix
        ]);
        # The preview app runs outside nix develop. Nested PORT also
        # sanitizes its environment before invoking desktop-start.
        previewGraphics = ''
          export LIBGL_DRIVERS_PATH=${pkgs.mesa}/lib/dri
          export __EGL_VENDOR_LIBRARY_FILENAMES=${pkgs.mesa}/share/glvnd/egl_vendor.d/50_mesa.json
          export VK_DRIVER_FILES="$(${pkgs.python3}/bin/python3 -IB -c 'import glob; print(":".join(sorted(glob.glob("${pkgs.mesa}/share/vulkan/icd.d/*.json"))))')"
        '';
        desktopStart = pkgs.writeShellScriptBin "starflux-desktop-start" ''
          ${previewGraphics}
          export STARFLUX_REMOTE_PATH=${remotePath}
          exec ${pkgs.python3}/bin/python3 -IB ${pilotSource}/scripts/remote-preflight.py --desktop-start "$@"
        '';
        gst = pkgs.gst_all_1;
        plugins = [ gst.gst-plugins-base gst.gst-plugins-good gst.gst-plugins-bad gst.gst-plugins-ugly gst.gst-libav ];
        native = plugins ++ (with pkgs; [ wayland libxkbcommon libdrm libgbm libGL pixman udev vulkan-loader alsa-lib ffmpeg gst.gstreamer ]);
        alsaPluginDir = pkgs.runCommand "starflux-alsa-plugins" {} ''
          mkdir -p $out
          ln -s ${pkgs.pipewire}/lib/alsa-lib/*.so $out/
          ln -s ${pkgs.alsa-plugins}/lib/alsa-lib/*.so $out/
        '';
        cargoToml = builtins.fromTOML (builtins.readFile ./Cargo.toml);
        package = pkgs.rustPlatform.buildRustPackage {
          STARFLUX_ANDROID_REVIEW = "${androidReview}/bin/starflux-android-review";
          STARFLUX_PREVIEW_NIX = "${pkgs.nix}/bin/nix";
          pname = "starflux";
          version = cargoToml.package.version;
          src = pkgs.lib.cleanSourceWith {
            src = ./.;
            # Distribution recipes do not change the Nix program. Keep its
            # derivation stable while AppImage/Arch packaging is verified.
            filter = path: type:
              let relative = pkgs.lib.removePrefix "${toString ./.}/" path;
              in pkgs.lib.cleanSourceFilter path type
                && builtins.baseNameOf path != ".github"
                && !(builtins.elem relative [ "scripts/dist" "packaging/AppRun" "packaging/arch" "docs/releases" ]);
          };
          # Keep pure evaluation available for the development shell.
          postPatch = pkgs.lib.optionalString (builtins.getEnv "PWD" != "") (
            ''
              # Cargo tests verify the same manifest and helpers as the launcher.
              cp ${pilotSource}/scripts/* scripts/
            '' +
            pkgs.lib.optionalString (!(builtins.pathExists ./scripts/portfolio-planner.py)) ''
              cp ${pilotFile "portfolio-planner.py"} scripts/portfolio-planner.py
            '' + pkgs.lib.optionalString (!(builtins.pathExists ./src/portfolio_activity.rs)) ''
              cp ${checkoutFile "src" "portfolio_activity.rs"} src/portfolio_activity.rs
            ''
          );
          cargoLock.lockFile = ./Cargo.lock;
          cargoLock.allowBuiltinFetchGit = true;
          nativeBuildInputs = with pkgs; [ pkg-config clang makeWrapper ];
          nativeCheckInputs = with pkgs; [ python3 tmux openssh git ];
          buildInputs = native;
          GST_PLUGIN_SYSTEM_PATH_1_0 = pkgs.lib.concatMapStringsSep ":" (p: "${p}/lib/gstreamer-1.0") plugins;
          LIBCLANG_PATH = "${pkgs.llvmPackages.libclang.lib}/lib";
          BINDGEN_EXTRA_CLANG_ARGS = "-I${pkgs.ffmpeg.dev}/include";
          cargoBuildFlags = [ "--workspace" ];
          cargoTestFlags = [ "--workspace" "--all-features" ];
          preCheck = ''
            export XDG_DATA_HOME="$TMPDIR/starflux-check-data"
            mkdir -p "$XDG_DATA_HOME"
          '';
          postBuild = ''
            $CC -std=c11 -O2 -Wall -Wextra -Werror native/pty-proxy.c -o starflux-pty-proxy
          '';
          postInstall = ''
            install -m755 starflux-pty-proxy $out/bin/starflux-pty-proxy
            install -Dm644 LICENSE $out/share/licenses/starflux/LICENSE
            cp -R LICENSES/. $out/share/licenses/starflux/
            install -Dm644 README.md $out/share/doc/starflux/README.md
            install -Dm644 ${./packaging/starflux.desktop} $out/share/applications/starflux.desktop
            install -Dm644 ${./packaging/starflux.svg} $out/share/icons/hicolor/scalable/apps/starflux.svg
            for program in starflux starflux-terminal-client; do
              wrapProgram $out/bin/$program \
                --prefix PATH : ${pkgs.lib.makeBinPath [ pkgs.python3 pkgs.openssh pkgs.xwayland pkgs.pulseaudio pkgs.pipewire pkgs.kitty pkgs.libnotify pkgs.wl-clipboard ]} \
                --prefix LD_LIBRARY_PATH : ${pkgs.lib.makeLibraryPath native} \
                --set ALSA_PLUGIN_DIR ${alsaPluginDir} \
                --set GST_PLUGIN_SYSTEM_PATH_1_0 ${pkgs.lib.concatMapStringsSep ":" (p: "${p}/lib/gstreamer-1.0") plugins}
            done
          '';
          meta = with pkgs.lib; {
            description = cargoToml.package.description;
            homepage = cargoToml.package.repository;
            license = licenses.mit;
            platforms = platforms.linux;
            mainProgram = "starflux";
          };
        };
      in {
        packages.default = package;
        packages.starflux = package;
        packages.android-control = androidControl;
        # nix run admits the attempt before realising the remote closure.
        # Keep the exact derivation (and its sources) alive without requesting
        # its output. nix build .#preview still builds the complete launcher.
        apps.preview = let
          remote = self.devShells.${system}.remote;
          runtime = pkgs.writeText "preview-runtime.json" (builtins.toJSON {
            inherit (remote) STARFLUX_REMOTE_TOOLS STARFLUX_REMOTE_PATH;
            STARFLUX_REMOTE_SOURCE = "${pilotSource}";
            STARFLUX_HYPRCTL = "${pkgs.hyprland}/bin/hyprctl";
          });
          bootstrap = pkgs.writeShellScriptBin "preview" ''
            ${previewGraphics}
            exec ${pkgs.python3}/bin/python3 -IB ${pilotSource}/scripts/prepare-preview.py \
              --bootstrap ${pkgs.nix}/bin/nix ${builtins.unsafeDiscardOutputDependency runtime.drvPath} "$@"
          '';
        in {
          type = "app";
          program = "${bootstrap}/bin/preview";
        };
        packages.preview =
          let remote = self.devShells.${system}.remote;
          in pkgs.writeShellScriptBin "preview" ''
            ${previewGraphics}
            export STARFLUX_REMOTE_TOOLS=${pkgs.lib.escapeShellArg remote.STARFLUX_REMOTE_TOOLS}
            export STARFLUX_REMOTE_PATH=${remote.STARFLUX_REMOTE_PATH}
            export STARFLUX_REMOTE_SOURCE=${pilotSource}
            export STARFLUX_HYPRCTL=${pkgs.hyprland}/bin/hyprctl
            exec ${pkgs.python3}/bin/python3 -IB ${pilotSource}/scripts/prepare-preview.py --godvii "$@"
          '';
        checks.default = package;
        checks.editor = pkgs.runCommand "starflux-editor-smoke" {} ''
          export HOME="$TMPDIR/home"
          mkdir -p "$HOME" "$out"
          for slot in a b; do
            mkdir "eve-$slot"
            (cd "eve-$slot"
             printf '%s\n' "$slot" > project
             ${editor}/bin/nvim --headless project '+write proof' '+quit'
             cmp project proof
             cp proof "$out/$slot")
          done
        '';
        checks.smoke = pkgs.runCommand "starflux-smoke" {} ''
          ${package}/bin/starflux --version
          ${package}/bin/starflux agent skill > skill.md
          cmp skill.md ${./docs/agent-skill.md}
          ${package}/bin/starflux --themes > $out
          ${package}/bin/starflux-terminal-client --help
          ${package}/bin/starflux-pty-proxy --help
        '';
        devShells.remote =
          assert pkgs.codex.pname == "codex";
          assert agentPkgs.claude-code.pname == "claude-code";
          pkgs.mkShell {
            inputsFrom = [ self.devShells.${system}.default ];
            packages = [ desktopStart androidControl editor package pkgs.codex pkgs.git pkgs.bashInteractive ] ++ claude;
            STARFLUX_REMOTE_TOOLS = builtins.toJSON (builtins.mapAttrs
              (name: pkg: "${pkg}/bin/${name}") ({
                nvim = editor;
                starflux = package;
                starflux-desktop-start = desktopStart;
                starflux-android = androidControl;
                bash = pkgs.bashInteractive;
                inherit (pkgs) git codex kitty nix python3 tmux;
                env = pkgs.coreutils;
                ssh = pkgs.openssh;
              } // pkgs.lib.optionalAttrs (claude != []) {
                claude = agentPkgs.claude-code;
              }));
            STARFLUX_REMOTE_SOURCE = "${pilotSource}";
            STARFLUX_REMOTE_PATH = "${desktopStart}/bin:${remotePath}";
          };
        devShells.default = pkgs.mkShell {
          packages = with pkgs; [ rustc cargo rustfmt clippy cargo-deny pkg-config python3 util-linux tmux openssh xwayland pulseaudio pipewire sway wl-clipboard ];
          buildInputs = native;
          ALSA_PLUGIN_DIR = alsaPluginDir;
          GST_PLUGIN_SYSTEM_PATH_1_0 = pkgs.lib.concatMapStringsSep ":" (p: "${p}/lib/gstreamer-1.0") plugins;
          LIBCLANG_PATH = "${pkgs.llvmPackages.libclang.lib}/lib";
          BINDGEN_EXTRA_CLANG_ARGS = "-I${pkgs.ffmpeg.dev}/include";
          shellHook = ''
            export VK_DRIVER_FILES="$(python3 -c 'import glob; print(":".join(glob.glob("${pkgs.mesa}/share/vulkan/icd.d/*.json")))')"
          '';
          LD_LIBRARY_PATH = pkgs.lib.makeLibraryPath native;
          LIBGL_DRIVERS_PATH = "${pkgs.mesa}/lib/dri";
          __EGL_VENDOR_LIBRARY_FILENAMES = "${pkgs.mesa}/share/glvnd/egl_vendor.d/50_mesa.json";
        };
      });
}
