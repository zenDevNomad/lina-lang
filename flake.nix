{
  description = "Lina CLI and language server";
  inputs.nixpkgs.url = "github:NixOS/nixpkgs/a349d4b3ce421fa2a68b233bf13609665ebf0884";

  outputs = { self, nixpkgs }:
    let
      manifest = builtins.fromJSON (builtins.readFile ./website/src/generated/downloads.json);
      targets = {
        x86_64-linux = "x86_64-unknown-linux-musl";
        aarch64-linux = "aarch64-unknown-linux-musl";
        x86_64-darwin = "x86_64-apple-darwin";
        aarch64-darwin = "aarch64-apple-darwin";
      };
    in {
      packages = builtins.mapAttrs (system: target:
        let
          pkgs = nixpkgs.legacyPackages.${system};
          asset = builtins.head (builtins.filter (d: d.target == target) manifest.downloads);
        in {
          default = pkgs.stdenvNoCC.mkDerivation {
            pname = "lina-lang";
            version = manifest.version;
            src = pkgs.fetchurl {
              url = "https://github.com/zenDevNomad/lina-lang/releases/download/cli-${manifest.version}/${asset.file}";
              sha256 = asset.sha256;
            };
            # Preserve the signed executables byte for byte.
            dontFixup = true;
            installPhase = ''
              mkdir -p "$out/bin" "$out/share/doc/lina"
              install -m755 lina lina-lsp "$out/bin/"
              cp LICENSE NOTICE *.html *.txt "$out/share/doc/lina/"
            '';
            meta = {
              mainProgram = "lina";
              license = pkgs.lib.licenses.asl20;
              platforms = builtins.attrNames targets;
            };
          };
        }) targets;
    };
}
