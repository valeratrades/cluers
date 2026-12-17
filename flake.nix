{
  inputs = {
    v_flakes.url = "github:EV-Main/v_flakes?ref=v1.6";
  };

  outputs = inputs@{ self, v_flakes, ... }:
    let inherit (v_flakes) nixpkgs; in
    v_flakes.flake-parts.lib.mkFlake { inherit inputs; } {
      systems = nixpkgs.lib.systems.flakeExposed;

      perSystem = { config, self', inputs', system, ... }:
        let
          pkgs = import nixpkgs { inherit system; };
          inherit (pkgs) lib;
          pname = "pluely";
          version = "0.1.15";

          rust = v_flakes.rs.default_nightly system;
          rs = v_flakes.rs {
            inherit pkgs rust;
            cargoRoot = "src-tauri";
            build.enable = false; # src-tauri/build.rs is tauri's
          };

          files = v_flakes.files;

          github = v_flakes.github {
            inherit pkgs pname;
            syncFork = true;
          };

          combined = v_flakes.utils.combine {
            inherit rust;
            modules = [
              rs
              github
              { shellHook = v_flakes.utils.mkShellHook ''
                  cp -f ${(files.gitattributes) { inherit pkgs; lfs = false; }} ./.gitattributes
                '';
              }
            ];
          };

          gstPlugins = with pkgs.gst_all_1; [ gstreamer gst-plugins-base gst-plugins-good gst-plugins-bad ];

          linuxDeps = with pkgs; [
            # Tauri/WebKit runtime
            webkitgtk_4_1
            gtk3
            cairo
            gdk-pixbuf
            glib
            dbus
            openssl
            librsvg
            libsoup_3
            libayatana-appindicator
            # Audio (cpal + libpulse-binding in Cargo.toml)
            alsa-lib
            libpulseaudio
          ] ++ gstPlugins; # WebKit media pipeline needs appsink/appsrc/autoaudiosink

          systemDeps = lib.optionals pkgs.stdenv.hostPlatform.isLinux linuxDeps;
          # Wayland screenshots (src-tauri/src/screenshots.rs)
          runtimeBins = lib.optionals pkgs.stdenv.hostPlatform.isLinux [ pkgs.grim ];

          # the server the `whisper-local` STT provider (src/config/stt.constants.ts) points at, alive while the app is
          whisperServer = ''
            models="''${XDG_DATA_HOME:-$HOME/.local/share}/whisper-cpp/models"
            model="$models/ggml-large-v3-turbo-q5_0.bin"
            if [ ! -f "$model" ]; then
              mkdir -p "$models"
              whisper-cpp-download-ggml-model large-v3-turbo-q5_0 "$models"
            fi
            # an integrated GPU is ~15x slower; GGML_VK_VISIBLE_DEVICES indexes the Vulkan list as vulkaninfo does, unlike -dev (ggml's own list)
            dev=$(vulkaninfo --summary 2>/dev/null | awk '/^GPU[0-9]+:/{i=substr($1,4)+0} /PHYSICAL_DEVICE_TYPE_DISCRETE_GPU/ && d == "" {d=i} END{print d}')
            env -u GGML_VK_VISIBLE_DEVICES ''${dev:+GGML_VK_VISIBLE_DEVICES="$dev"} whisper-server -m "$model" -l auto --host 127.0.0.1 --port 8178 &
            whisper=$!
            trap 'kill $whisper 2>/dev/null || true' EXIT # already gone when the port was taken
          '';
          whisperInputs = [ pkgs.whisper-cpp-vulkan pkgs.vulkan-tools pkgs.gawk ];

          dev = pkgs.writeShellApplication {
            name = "pluely-dev";
            runtimeInputs = [ rust pkgs.nodejs_22 pkgs.pkg-config pkgs.openssl ] ++ systemDeps ++ whisperInputs ++ runtimeBins;
            text = ''
              export LD_LIBRARY_PATH="${lib.makeLibraryPath systemDeps}''${LD_LIBRARY_PATH:+:$LD_LIBRARY_PATH}"
              export RUST_BACKTRACE=1
              export GST_PLUGIN_SYSTEM_PATH_1_0="${lib.makeSearchPath "lib/gstreamer-1.0" gstPlugins}"
              npm install --legacy-peer-deps
              ${whisperServer}
              npm run tauri dev "$@"
            '';
          };

          run = pkgs.writeShellApplication {
            name = "pluely-run";
            runtimeInputs = whisperInputs ++ runtimeBins;
            text = ''
              ${whisperServer}
              ${self'.packages.default}/bin/${pname} "$@"
            '';
          };
        in
        {
          _module.args.pkgs = pkgs;

          apps.default = {
            type = "app";
            program = "${run}/bin/pluely-run";
            meta.description = "built app, with the local whisper server";
          };

          # `nix run .#dev` — npm install + tauri dev with runtime libs on LD_LIBRARY_PATH
          apps.dev = {
            type = "app";
            program = "${dev}/bin/pluely-dev";
            meta.description = "npm install + tauri dev, with the local whisper server";
          };

          # `nix build` — runs npm install then tauri build
          packages.default = pkgs.stdenv.mkDerivation {
            inherit pname version;
            src = ./.;

            # Update these hashes after the first failed `nix build` run:
            #   npm hash: copy from the error output of fetchNpmDeps
            #   cargo hash: copy from the error output of fetchCargoVendor
            npmDeps = pkgs.fetchNpmDeps {
              src = ./.;
              fetcherVersion = 2;
              hash = "sha256-dwKqaa3+WnAPEWBmzxPGZ8/bWzfMrmzo8BQl/rsNzZE=";
            };

            npmFlags = [ "--legacy-peer-deps" ];
            cargoDeps = pkgs.rustPlatform.fetchCargoVendor {
              src = ./src-tauri;
              hash = "sha256-Ln1ma1Kl5LzA8IBupNZmUnmJwet0wQKPqoAoUBJDf5U=";
            };

            nativeBuildInputs = [
              rust
              pkgs.nodejs_22
              pkgs.pkg-config
              pkgs.mold # .cargo/config.toml links with it
              pkgs.npmHooks.npmConfigHook
              pkgs.rustPlatform.cargoSetupHook
            ] ++ lib.optionals pkgs.stdenv.hostPlatform.isLinux [ pkgs.wrapGAppsHook3 ];

            buildInputs = systemDeps;

            cargoRoot = "src-tauri";

            buildPhase = ''
              npm run tauri build -- --no-bundle
            '';

            installPhase = ''
              install -Dm755 src-tauri/target/release/${pname} $out/bin/${pname}
            '';
          };

          devShells.default = pkgs.mkShell {
            packages = [
              rust
              pkgs.nodejs_22
              pkgs.pkg-config
              pkgs.openssl
              pkgs.espeak-ng # VAD fixture generator (src-tauri/tests/fixtures/vad/gen.sh)
              pkgs.sox
            ] ++ systemDeps ++ runtimeBins ++ combined.enabledPackages;

            env = {
              RUST_BACKTRACE = 1;
              GST_PLUGIN_SYSTEM_PATH_1_0 = lib.makeSearchPath "lib/gstreamer-1.0" gstPlugins;
              RUST_LIB_BACKTRACE = 0;
              RUSTUP_TOOLCHAIN = "${rust}"; # ~/.cargo/bin rustup proxies shadow PATH for cargo subcommands
            };

            shellHook = combined.shellHook;
          };
        };
    };
}
