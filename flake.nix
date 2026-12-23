{
  description = "fidus: accepts code from an AI only once Verus proves that it meets its contract";

  inputs = {
    nixpkgs.url = "github:NixOS/nixpkgs/nixos-unstable";
    rust-overlay = {
      url = "github:oxalica/rust-overlay";
      inputs.nixpkgs.follows = "nixpkgs";
    };
  };

  outputs =
    {
      self,
      nixpkgs,
      rust-overlay,
    }:
    let
      inherit (nixpkgs) lib;

      # The platforms Verus publishes binaries for.
      verusFor = {
        x86_64-linux = {
          name = "x86-linux";
          hash = "sha256-+LoUNM4EI4JFPWptSbWBo6wgapLP+DgdVMxbeiurIgA=";
        };
        aarch64-linux = {
          name = "arm64-linux";
          hash = "sha256-av8YFsYNb3SDCdr6jmSETDnWQJtdMloTVcjBgSbwAlc=";
        };
        aarch64-darwin = {
          name = "arm64-macos";
          hash = "sha256-SfsUx9m3n1+uHa7W97Auz+x3gSZkqirpmLOf9/YXbsw=";
        };
      };
      each = f: lib.mapAttrs (system: _: f system) verusFor;

      build = each (system: rec {
        pkgs = import nixpkgs {
          inherit system;
          overlays = [ rust-overlay.overlays.default ];
        };
        rust = pkgs.rust-bin.fromRustupToolchainFile ./rust-toolchain.toml;

        verus = pkgs.stdenv.mkDerivation rec {
          pname = "verus";
          version = "0.2026.12.20.7c69201";
          src = pkgs.fetchzip {
            url = "https://github.com/verus-lang/verus/releases/download/release%2F${version}/verus-${version}-${verusFor.${system}.name}.zip";
            inherit (verusFor.${system}) hash;
          };
          nativeBuildInputs = [
            pkgs.makeWrapper
          ]
          ++ lib.optional pkgs.stdenv.hostPlatform.isLinux pkgs.autoPatchelfHook;
          buildInputs = lib.optionals pkgs.stdenv.hostPlatform.isLinux [
            pkgs.stdenv.cc.cc.lib
            rust
          ];
          dontStrip = true;
          installPhase = ''
            mkdir -p $out/libexec $out/bin
            cp -r . $out/libexec/verus
            # In its own folder: fidus looks for vstd and Z3 next to the program it runs.
            wrapProgram $out/libexec/verus/verus \
              --set VERUS_USE_RUSTUP 0 \
              --prefix PATH : ${rust}/bin \
              --prefix ${lib.optionalString pkgs.stdenv.hostPlatform.isDarwin "DY"}LD_LIBRARY_PATH : ${rust}/lib
            ln -s $out/libexec/verus/verus $out/bin/verus
          '';
          meta.license = lib.licenses.mit;
        };

        fidus =
          (pkgs.makeRustPlatform {
            cargo = rust;
            rustc = rust;
          }).buildRustPackage
            {
              pname = "cargo-fidus";
              inherit ((lib.importTOML ./Cargo.toml).workspace.package) version;
              src = self;
              cargoLock.lockFile = ./Cargo.lock;
              nativeBuildInputs = [ pkgs.makeWrapper ];
              nativeCheckInputs = [ verus ];
              postInstall = ''
                wrapProgram $out/bin/cargo-fidus --prefix PATH : ${verus}/bin
              '';
              meta = {
                mainProgram = "cargo-fidus";
                license = [
                  lib.licenses.mit
                  lib.licenses.asl20
                ];
              };
            };
      });
    in
    {
      packages = each (system: {
        inherit (build.${system}) verus;
        default = build.${system}.fidus;
      });
      overlays.default = final: _: {
        cargo-fidus = build.${final.stdenv.hostPlatform.system}.fidus;
      };
      devShells = each (system: {
        default = build.${system}.pkgs.mkShell {
          packages = [
            build.${system}.rust
            build.${system}.verus
          ];
        };
      });
    };
}
