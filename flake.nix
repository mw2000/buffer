{
  description = "Buffer: a fast, keyboard-first RSS reader built on GPUI";

  inputs.nixpkgs.url = "github:NixOS/nixpkgs/nixos-unstable";

  outputs =
    { self, nixpkgs }:
    let
      inherit (nixpkgs) lib;
      # GPUI builds on macOS only with Xcode's Metal compiler, which the
      # Nix sandbox does not have, so the flake is Linux-only.
      systems = [
        "x86_64-linux"
        "aarch64-linux"
      ];
      forEachSystem = f: lib.genAttrs systems (system: f nixpkgs.legacyPackages.${system});
    in
    {
      packages = forEachSystem (pkgs: {
        default = self.packages.${pkgs.stdenv.hostPlatform.system}.buffer;
        buffer = pkgs.callPackage ./nix/package.nix { };
      });

      apps = forEachSystem (pkgs: {
        default = {
          type = "app";
          program = lib.getExe self.packages.${pkgs.stdenv.hostPlatform.system}.buffer;
          meta.description = "Run Buffer";
        };
      });

      overlays.default = final: _prev: {
        buffer = final.callPackage ./nix/package.nix { };
      };

      nixosModules.default =
        { config, pkgs, ... }:
        let
          cfg = config.programs.buffer;
        in
        {
          options.programs.buffer = {
            enable = lib.mkEnableOption "Buffer, a keyboard-first RSS reader";
            package = lib.mkOption {
              type = lib.types.package;
              default = self.packages.${pkgs.stdenv.hostPlatform.system}.buffer;
              defaultText = lib.literalExpression "buffer.packages.\${pkgs.stdenv.hostPlatform.system}.buffer";
              description = "The Buffer package to install.";
            };
          };
          config = lib.mkIf cfg.enable {
            environment.systemPackages = [ cfg.package ];
          };
        };

      devShells = forEachSystem (pkgs: {
        default = pkgs.mkShell {
          inputsFrom = [ self.packages.${pkgs.stdenv.hostPlatform.system}.buffer ];
          packages = [
            pkgs.clippy
            pkgs.rustfmt
            pkgs.rust-analyzer
          ];
          # `cargo run` binaries have no RUNPATH; GPUI dlopens these.
          LD_LIBRARY_PATH =
            lib.makeLibraryPath
              self.packages.${pkgs.stdenv.hostPlatform.system}.buffer.runtimeLibraries;
        };
      });

      formatter = forEachSystem (pkgs: pkgs.nixfmt);
    };
}
