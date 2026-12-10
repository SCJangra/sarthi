{
  inputs = {
    nixpkgs.url = "github:NixOS/nixpkgs/nixos-unstable";

    flake-utils = {
      url = "github:numtide/flake-utils";
      inputs.nixpkgs.follows = "nixpkgs";
    };

    fenix = {
      url = "github:nix-community/fenix";
      inputs.nixpkgs.follows = "nixpkgs";
    };

    serena = {
      url = "github:oraios/serena";
      inputs.nixpkgs.follows = "nixpkgs";
    };
  };

  outputs = { nixpkgs, serena, flake-utils, fenix, ... }: flake-utils.lib.eachDefaultSystem (system:
    let
      pkgs = import nixpkgs { inherit system; };
      fenixLib = fenix.packages.${system};
      rustToolchain = fenixLib.stable.toolchain;
      rustPlatform = pkgs.makeRustPlatform { cargo = rustToolchain; rustc = rustToolchain; };

      # Loaded at runtime by winit and wgpu, not linked: X11's for winit's X11 backend, libGL for wgpu's OpenGL
      # backend where Vulkan isn't available.
      runtimeLibraries = with pkgs; [
        wayland
        libxkbcommon
        vulkan-loader
        libGL
        libX11
        libXcursor
        libXrandr
        libXi
      ];
    in
    {
      packages.default = rustPlatform.buildRustPackage {
        pname = "sarthi";
        version = (pkgs.lib.importTOML ./Cargo.toml).workspace.package.version;
        src = ./.;
        cargoLock.lockFile = ./Cargo.lock;

        # The tests need a GPU, fonts and Neovim, which the build sandbox doesn't have.
        doCheck = false;

        postFixup = ''
          patchelf --add-rpath ${pkgs.lib.makeLibraryPath runtimeLibraries} $out/bin/sarthi
        '';

        # The launcher entry, for desktops to list Sarthi and open files with it.
        postInstall = ''
          install -Dm644 extra/linux/sarthi.desktop -t $out/share/applications
        '';
      };

      devShells.default = pkgs.mkShell {
        packages = with pkgs; [
          serena.packages.${system}.default
          rustToolchain
          wgsl-analyzer
          nil
        ];

        env.LD_LIBRARY_PATH = pkgs.lib.makeLibraryPath runtimeLibraries;

        # Use Vulkan drivers from this flake's mesa instead of the system's.
        env.VK_DRIVER_FILES = "${pkgs.mesa}/share/vulkan/icd.d";
      };
    });
}

