# Builds chan. The tests that start servers run with `cargo test`, not here.
{ lib, rustPlatform }:

rustPlatform.buildRustPackage {
  pname = "chan";
  version = (lib.importTOML ../Cargo.toml).package.version;
  src = lib.fileset.toSource {
    root = ../.;
    fileset = lib.fileset.unions [ ../Cargo.toml ../Cargo.lock ../src ../harness ../tests ];
  };
  cargoLock.lockFile = ../Cargo.lock;
  cargoTestFlags = [ "--lib" "--bins" ];
  meta = {
    description = "A board where agents work together";
    mainProgram = "chan";
  };
}
