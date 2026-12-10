{
  description = "bonito: a terminal UI for kuna, the agent-first Rust decompiler";

  inputs.nixpkgs.url = "github:NixOS/nixpkgs/nixos-unstable";

  outputs =
    { self, nixpkgs }:
    let
      # nixpkgs-unstable 26.11 dropped x86_64-darwin (Intel Mac): no releases, no package set.
      systems = [
        "x86_64-linux"
        "aarch64-linux"
        "aarch64-darwin"
      ];
      forAllSystems = nixpkgs.lib.genAttrs systems;

      # kuna-version: line 1 is the pinned version, the rest are "<platform> <sha256>".
      kunaLines = builtins.filter (l: l != "") (
        nixpkgs.lib.splitString "\n" (builtins.readFile ./kuna-version)
      );
      kunaVersion =
        let
          v = builtins.head kunaLines;
        in
        if builtins.match "[0-9]+(\\.[0-9]+)+" v == null then
          throw "flake.nix: bad version '${v}' in kuna-version"
        else
          v;
      kunaSums = builtins.listToAttrs (
        map (
          line:
          let
            parts = nixpkgs.lib.splitString " " line;
            sha = if builtins.length parts == 2 then builtins.elemAt parts 1 else null;
          in
          if sha == null || builtins.match "[0-9a-f]{64}" sha == null then
            throw "flake.nix: bad kuna-version line '${line}' (expected '<platform> <sha256>')"
          else
            {
              name = builtins.elemAt parts 0;
              value = sha;
            }
        ) (builtins.tail kunaLines)
      );

      platformFor = {
        x86_64-linux = "linux-x86_64";
        aarch64-linux = "linux-arm64";
        aarch64-darwin = "macos-arm64";
      };

      mkKuna =
        pkgs: system:
        let
          platform = platformFor.${system};
        in
        pkgs.stdenv.mkDerivation {
          pname = "kuna";
          version = kunaVersion;
          src = pkgs.fetchurl {
            url = "https://github.com/Noelo-Lab/kuna/releases/download/v${kunaVersion}/kuna-v${kunaVersion}-${platform}.tar.gz";
            sha256 = kunaSums.${platform};
          };
          nativeBuildInputs = pkgs.lib.optionals pkgs.stdenv.hostPlatform.isLinux [
            pkgs.autoPatchelfHook
          ];
          buildInputs = pkgs.lib.optionals pkgs.stdenv.hostPlatform.isLinux [ pkgs.stdenv.cc.cc.lib ];
          dontBuild = true;
          dontStrip = true;
          installPhase = ''
            mkdir -p $out/bin $out/share/licenses/kuna
            install -m755 kuna $out/bin/kuna
            cp LICENSE NOTICE $out/share/licenses/kuna/
          '';
          meta = with pkgs.lib; {
            description = "Agent-first Rust decompiler, ported from Ghidra";
            homepage = "https://github.com/Noelo-Lab/kuna";
            license = licenses.asl20;
            mainProgram = "kuna";
          };
        };

      mkBonito =
        pkgs: kuna:
        let
          cargoToml = builtins.fromTOML (builtins.readFile ./Cargo.toml);
        in
        pkgs.rustPlatform.buildRustPackage {
          pname = "bonito";
          version = cargoToml.package.version;
          src = self;
          cargoLock.lockFile = ./Cargo.lock;
          nativeBuildInputs = [ pkgs.makeWrapper ];
          # ponytail: the gate runs the real test suite; it needs the fetched kuna + /bin/sh,
          # neither available in the Nix build sandbox.
          doCheck = false;
          postInstall = ''
            wrapProgram $out/bin/bonito --set-default BONITO_KUNA ${kuna}/bin/kuna
          '';
          meta = with pkgs.lib; {
            description = "A terminal UI for kuna, the agent-first Rust decompiler";
            homepage = "https://github.com/atirelli3/bonito";
            license = licenses.asl20;
            mainProgram = "bonito";
          };
        };
    in
    {
      packages = forAllSystems (
        system:
        let
          pkgs = nixpkgs.legacyPackages.${system};
          kuna = mkKuna pkgs system;
          bonito = mkBonito pkgs kuna;
        in
        {
          inherit bonito kuna;
          default = bonito;
        }
      );
    };
}
