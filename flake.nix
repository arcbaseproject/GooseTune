{
  description = "GooseTune Linux performance monitor";
  inputs.nixpkgs.url = "github:NixOS/nixpkgs/nixos-unstable";
  outputs = { self, nixpkgs }:
    let
      system = "x86_64-linux";
      pkgs = nixpkgs.legacyPackages.${system};
      # GPUI loads the Wayland, Vulkan and font libraries at run time.
      libraries = with pkgs; [ libxkbcommon xorg.libxcb freetype fontconfig wayland vulkan-loader ];
    in {
      packages.${system}.default = pkgs.rustPlatform.buildRustPackage {
        pname = "goosetune"; version = "0.1.0"; src = self;
        cargoRoot = "app";
        buildAndTestSubdir = "app";
        cargoLock.lockFile = ./app/Cargo.lock;
        nativeBuildInputs = [ pkgs.pkg-config pkgs.python3 pkgs.makeWrapper ];
        buildInputs = libraries;
        postInstall = ''
          install -m755 tools/goosetune-* $out/bin/
          cp helper/goosetune_devices.py $out/bin/
          patchShebangs $out/bin
          wrapProgram $out/bin/goosetune --prefix LD_LIBRARY_PATH : ${pkgs.lib.makeLibraryPath libraries}
          install -Dm644 packaging/goosetune.desktop $out/share/applications/goosetune.desktop
          install -Dm644 assets/goosetune.svg $out/share/icons/hicolor/scalable/apps/goosetune.svg
        '';
      };
    };
}
