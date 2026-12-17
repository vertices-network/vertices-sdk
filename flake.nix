{
  description = "Vertices SDK development environment";

  inputs.nixpkgs.url = "github:NixOS/nixpkgs/nixos-unstable";
  inputs.rust-overlay = {
    url = "github:oxalica/rust-overlay";
    inputs.nixpkgs.follows = "nixpkgs";
  };

  outputs = { self, nixpkgs, rust-overlay }:
    let
      systems = [ "aarch64-darwin" "x86_64-darwin" "aarch64-linux" "x86_64-linux" ];
      forAllSystems = nixpkgs.lib.genAttrs systems;
    in
    {
      devShells = forAllSystems (system:
        let
          pkgs = import nixpkgs {
            inherit system;
            overlays = [ rust-overlay.overlays.default ];
          };
          rustToolchain = pkgs.rust-bin.stable."1.99.1".minimal.override {
            extensions = [ "clippy" "rustfmt" "rust-src" ];
            targets = [ "thumbv8m.main-none-eabi" "riscv32imac-unknown-none-elf" "wasm32-unknown-unknown" ];
          };
        in
        {
          default = pkgs.mkShell {
            packages = with pkgs; [
              rustToolchain
              rust-analyzer
              cmake
              openssl.bin
              espflash
              just
              (python3.withPackages (ps: [ ps.markdown-it-py ps.pygments ps.pyserial ]))
              pre-commit
              jq
              git
              nodejs_22
            ];

            shellHook = ''
              export RUST_BACKTRACE=1
              echo "Vertices environment ready: Rust $(rustc --version)"
            '';
          };
        });
    };
}
