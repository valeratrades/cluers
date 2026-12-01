{
  inputs = {
    nixpkgs.url = "github:NixOS/nixpkgs/549bd84d6279f9852cae6225e372cc67fb91a4c1";
    rust-overlay.url = "github:oxalica/rust-overlay/adf987c76af8d17b8256d23631bcf203f81e1a63";
    flake-parts.url = "github:hercules-ci/flake-parts/0678d8986be1661af6bb555f3489f2fdfc31f6ff";
    v_flakes.url = "github:valeratrades/v_flakes?ref=v1.6";
  };

  outputs = inputs@{ self, nixpkgs, rust-overlay, flake-parts, v_flakes, ... }:
    flake-parts.lib.mkFlake { inherit inputs; } {
      systems = nixpkgs.lib.systems.flakeExposed;

      perSystem = { config, self', inputs', system, ... }:
        let
          pkgs = import nixpkgs {
            inherit system;
            overlays = [ (import rust-overlay) ];
          };
          inherit (pkgs) lib;
          pname = "pluely";
          version = "0.1.15";

          rust = pkgs.rust-bin.stable.latest.default.override {
            extensions = [ "rust-src" "rust-analyzer" ];
          };

          files = v_flakes.files;

          github = v_flakes.github {
            inherit pkgs pname;
            syncFork = true;
          };

          combined = v_flakes.utils.combine {
            inherit rust;
            modules = [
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

          systemDeps = lib.optionals pkgs.stdenv.isLinux linuxDeps;

          # the server the `whisper-local` STT provider (src/config/stt.constants.ts) points at, alive while the app is
          whisperServer = ''
            models="''${XDG_DATA_HOME:-$HOME/.local/share}/whisper-cpp/models"
            model="$models/ggml-large-v3-turbo-q5_0.bin"
            if [ ! -f "$model" ]; then
              mkdir -p "$models"
              whisper-cpp-download-ggml-model large-v3-turbo-q5_0 "$models"
            fi
            # ggml numbers Vulkan devices in enumeration order; an integrated GPU first is ~15x slower
            dev=$(vulkaninfo --summary 2>/dev/null | awk '/^GPU[0-9]+:/{i=substr($1,4)+0} /PHYSICAL_DEVICE_TYPE_DISCRETE_GPU/ && d == "" {d=i} END{print d}')
            whisper-server -m "$model" -l auto --host 127.0.0.1 --port 8178 ''${dev:+-dev "$dev"} &
            whisper=$!
            trap 'kill $whisper 2>/dev/null || true' EXIT # already gone when the port was taken
          '';
          whisperInputs = [ pkgs.whisper-cpp-vulkan pkgs.vulkan-tools pkgs.gawk ];

          dev = pkgs.writeShellApplication {
            name = "pluely-dev";
            runtimeInputs = [ rust pkgs.nodejs_22 pkgs.pkg-config pkgs.openssl ] ++ systemDeps ++ whisperInputs;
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
            runtimeInputs = whisperInputs;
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
          };

          # `nix run .#dev` — npm install + tauri dev with runtime libs on LD_LIBRARY_PATH
          apps.dev = {
            type = "app";
            program = "${dev}/bin/pluely-dev";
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
              hash = "sha256-JoAczNLTffa0S4U+08XDgG6LZpxhK/YmxXQPiZYs0fY=";
            };

            npmFlags = [ "--legacy-peer-deps" ];
            cargoDeps = pkgs.rustPlatform.fetchCargoVendor {
              src = ./src-tauri;
              hash = "sha256-hyrE5i2AHJ3g402F4/bGG1vGUC85AXMsoG/Jb0Olh2Q=";
            };

            nativeBuildInputs = [
              rust
              pkgs.nodejs_22
              pkgs.pkg-config
              pkgs.npmHooks.npmConfigHook
              pkgs.rustPlatform.cargoSetupHook
            ] ++ lib.optionals pkgs.stdenv.isLinux [ pkgs.wrapGAppsHook3 ];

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
            ] ++ systemDeps ++ combined.enabledPackages;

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
