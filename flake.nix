{
  description = "GooseTune Linux performance monitor";
  inputs = {
    nixpkgs.url = "github:NixOS/nixpkgs/nixos-unstable";
    mygoose = { url = "github:akeit0/mygoose/1a2e0c858ce6e5634b6f2c33733d134f00ebd00a"; flake = false; };
    goose = { url = "github:aardappel/goose/448efe7021f7e6a2357d20c717f1aa9c8798b2f2"; flake = false; };
  };
  outputs = { self, nixpkgs, mygoose, goose }:
    let
      system = "x86_64-linux";
      pkgs = nixpkgs.legacyPackages.${system};
      compiler = pkgs.stdenv.mkDerivation {
        pname = "goose-lang"; version = "git-448efe7"; src = goose;
        nativeBuildInputs = [ pkgs.cmake pkgs.python3 ];
        installPhase = ''
          mkdir -p $out/bin
          cp goose $out/bin/
          cp -r $src/stdlib $out/bin/
          cp -r tcclib $out/bin/
        '';
      };
    in {
      packages.${system}.default = pkgs.stdenv.mkDerivation {
        pname = "goosetune"; version = "0.1.0"; src = self;
        nativeBuildInputs = [ compiler pkgs.cmake pkgs.pkg-config pkgs.python3 ];
        buildInputs = [ pkgs.xorg.libX11 pkgs.pango pkgs.cairo ];
        dontUseCmakeConfigure = true;
        MYGOOSE_DIR = mygoose;
        installPhase = ''
          install -Dm755 build/goosetune $out/bin/goosetune
          install -m755 tools/goosetune-* $out/bin/
          cp helper/goosetune_devices.py $out/bin/
          patchShebangs $out/bin
          install -Dm644 packaging/goosetune.desktop $out/share/applications/goosetune.desktop
          install -Dm644 assets/goosetune.svg $out/share/icons/hicolor/scalable/apps/goosetune.svg
        '';
      };
    };
}
