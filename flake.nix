{
  description = "fidus: no da por bueno el código de una IA hasta que Verus demuestra que cumple su contrato";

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
      # Verus solo publica binarios para Linux en x86_64.
      system = "x86_64-linux";
      pkgs = import nixpkgs {
        inherit system;
        overlays = [ rust-overlay.overlays.default ];
      };
      inherit (pkgs) lib;
      rust = pkgs.rust-bin.fromRustupToolchainFile ./rust-toolchain.toml;

      verus = pkgs.stdenv.mkDerivation rec {
        pname = "verus";
        version = "0.2026.12.20.7c69201";
        src = pkgs.fetchzip {
          url = "https://github.com/verus-lang/verus/releases/download/release%2F${version}/verus-${version}-x86-linux.zip";
          hash = "sha256-+LoUNM4EI4JFPWptSbWBo6wgapLP+DgdVMxbeiurIgA=";
        };
        nativeBuildInputs = [
          pkgs.autoPatchelfHook
          pkgs.makeWrapper
        ];
        buildInputs = [
          pkgs.stdenv.cc.cc.lib
          rust
        ];
        dontStrip = true;
        installPhase = ''
          mkdir -p $out/libexec $out/bin
          cp -r . $out/libexec/verus
          makeWrapper $out/libexec/verus/verus $out/bin/verus \
            --set VERUS_USE_RUSTUP 0 \
            --prefix PATH : ${rust}/bin \
            --prefix LD_LIBRARY_PATH : ${rust}/lib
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
    in
    {
      packages.${system} = {
        inherit verus;
        default = fidus;
      };
      devShells.${system}.default = pkgs.mkShell {
        packages = [
          rust
          verus
        ];
      };
    };
}
