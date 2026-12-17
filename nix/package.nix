# Buffer, built from this checkout. Only the app is built (`-p buffer`):
# building the whole workspace would unify GPUI's test-support feature from
# crates/e2e into the app.
{
  lib,
  rustPlatform,
  pkg-config,
  librsvg,
  fontconfig,
  freetype,
  libxkbcommon,
  libxcb,
  libx11,
  wayland,
  vulkan-loader,
}:

let
  workspace = (lib.importTOML ../Cargo.toml).workspace.package;

  # Loaded with dlopen at runtime, so the binary's RUNPATH must name them.
  runtimeLibraries = [
    wayland
    vulkan-loader
    libxkbcommon
    libxcb
    libx11
  ];
in
rustPlatform.buildRustPackage {
  pname = "buffer";
  inherit (workspace) version;

  # Every workspace member's manifest must be present for Cargo to resolve
  # the workspace, including crates/xattr, which [patch.crates-io] points at.
  src = lib.fileset.toSource {
    root = ../.;
    fileset = lib.fileset.unions [
      ../Cargo.toml
      ../Cargo.lock
      ../bin
      ../crates
      ../assets/logo.svg
      ../packaging
    ];
  };

  cargoLock.lockFile = ../Cargo.lock;
  cargoBuildFlags = [
    "-p"
    "buffer"
    "--bin"
    "buffer"
  ];
  # There are no unit tests; dst, e2e, and fuzz are separate binaries.
  doCheck = false;

  nativeBuildInputs = [
    pkg-config
    librsvg
  ];
  buildInputs = [
    fontconfig
    freetype
    libxkbcommon
    libxcb
  ];

  postInstall = ''
    install -Dm644 packaging/buffer.desktop $out/share/applications/buffer.desktop
    install -Dm644 assets/logo.svg $out/share/icons/hicolor/scalable/apps/buffer.svg
    for size in 32 48 64 128 256 512; do
      dir=$out/share/icons/hicolor/''${size}x''${size}/apps
      mkdir -p $dir
      rsvg-convert -w $size -h $size assets/logo.svg -o $dir/buffer.png
    done
  '';

  postFixup = ''
    patchelf --add-rpath ${lib.makeLibraryPath runtimeLibraries} $out/bin/buffer
  '';

  passthru = { inherit runtimeLibraries; };

  meta = {
    description = "A fast, keyboard-first RSS reader in the style of NetNewsWire, built on GPUI";
    homepage = "https://github.com/mw2000/buffer";
    license = lib.licenses.mit;
    mainProgram = "buffer";
    platforms = lib.platforms.linux;
  };
}
